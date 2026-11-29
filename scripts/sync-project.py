"""Copies the tasks of PLAN.md into a GitHub project, which is then kept in step by
running this again. See docs/features/tracking.md.

Usage: sync-project.py [--dry-run] [--title TITLE]

PLAN.md decides: the project follows it, never the other way. Needs `gh`, signed in
with the `project` scope.
"""

import argparse
import json
import pathlib
import re
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
FIELD = "Plan milestone"
# GitHub asks for no more than 80 changes a minute.
PAUSE = 0.8
# How an item says that work on it has begun.
BEGUN = re.compile(r"\((?:all )?done\b|\(started\b|\(written, not tried|\bnot yet:")


def plain(text):
    """Markdown links as their text."""
    return re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)


def title_of(text):
    """A short name for an item, which what is later said of its progress leaves
    unchanged."""
    text = plain(text)
    begun = BEGUN.search(text)
    if begun:
        text = text[: begun.start()]
    text = text.strip(" ,;")
    if len(text) > 90:
        text = re.split(r"(?<=\w)(?:: |\. )", text)[0]
    if len(text) > 120:
        text = text[:120].rsplit(" ", 1)[0] + "…"
    return text


def read_plan(source):
    """The milestones in the order they are listed, and their tasks."""
    milestones, tasks = [], []
    section = source.split("\n## 3. Milestones", 1)[1].split("\n## 4.", 1)[0]
    milestone = part = None
    # The item being read: its indentation, whether it is done, and its lines.
    item = None

    def finish():
        if item is None:
            return
        done, text = item[1], " ".join(item[2])
        title = title_of(text)
        if part:
            title = f"{part}: {title}"
        taken = {task["title"] for task in tasks if task["milestone"] == milestone}
        number, name = 2, title
        while name in taken:
            name, number = f"{title} ({number})", number + 1
        status = "Done" if done else "In Progress" if BEGUN.search(text) else "Todo"
        body = f"{plain(text)}\n\nFrom PLAN.md, {milestone}."
        tasks.append({"title": name, "milestone": milestone, "status": status, "body": body})

    for line in section.splitlines():
        heading = re.match(r"(###|####) (M\d+ — .+|.+)", line)
        start = re.match(r"( *)- \[( |x)\] (.*)", line)
        goes_on = item is not None and line.startswith(" " * (item[0] + 2))
        if heading or start or not goes_on:
            finish()
            item = None
        if heading:
            level, name = heading.groups()
            named = re.match(r"(M\d+) — (.+)", name)
            if level == "###":
                part = None
                milestone = f"{named[1]} {named[2]}".replace(",", "") if named else None
                if milestone:
                    milestones.append(milestone)
            elif named:
                part = f"{named[1]} {named[2]}"
        elif start and milestone:
            indent, mark, text = start.groups()
            item = [len(indent), mark == "x", [text.strip()]]
        elif item:
            item[2].append(line.strip())
    finish()
    return milestones, tasks


def gh(*arguments):
    done = subprocess.run(["gh", *arguments], capture_output=True, text=True, cwd=ROOT)
    if done.returncode:
        sys.exit(f"gh {' '.join(arguments[:2])} failed: {done.stderr.strip()}")
    return done.stdout


def gh_json(*arguments):
    return json.loads(gh(*arguments, "--format", "json"))


def change(*arguments):
    out = gh(*arguments)
    time.sleep(PAUSE)
    return out


def find_project(title):
    """The project of a name, made private and linked to the repository if need be."""
    owner = ("--owner", "@me")
    listed = gh_json("project", "list", *owner, "--limit", "200")["projects"]
    found = [project for project in listed if project["title"] == title]
    if len(found) > 1:
        sys.exit(f"there are {len(found)} projects named {title}")
    if found:
        return found[0]
    project = json.loads(
        change("project", "create", *owner, "--title", title, "--format", "json")
    )
    print(f"made the project {project['url']}")
    repository = json.loads(gh("repo", "view", "--json", "name"))["name"]
    change("project", "link", str(project["number"]), *owner, "--repo", repository)
    return project


def find_fields(number, milestones):
    """The identifiers of the two fields set on each item, and of their options."""

    def listed():
        fields = gh_json(
            "project", "field-list", str(number), "--owner", "@me", "--limit", "50"
        )
        return {field["name"]: field for field in fields["fields"]}

    fields = listed()
    if FIELD not in fields:
        change(
            "project", "field-create", str(number), "--owner", "@me", "--name", FIELD,
            "--data-type", "SINGLE_SELECT",
            "--single-select-options", ",".join(milestones),
        )
        fields = listed()
    options = {
        name: {option["name"]: option["id"] for option in fields[name]["options"]}
        for name in (FIELD, "Status")
    }
    missing = [milestone for milestone in milestones if milestone not in options[FIELD]]
    if missing:
        sys.exit(
            f"add these options to the project's field {FIELD}, then run again: {missing}"
        )
    return {name: fields[name]["id"] for name in (FIELD, "Status")}, options


def graphql(query, **variables):
    arguments = ["api", "graphql", "-f", f"query={query}"]
    for name, value in variables.items():
        arguments += ["-f", f"{name}={value}"]
    return json.loads(gh(*arguments))["data"]


def wanted_views(milestones):
    """Each view's name, layout and filter: what is done and what is not, then a board
    of each milestone, whose columns are the statuses."""
    views = [
        ("Done", "TABLE_LAYOUT", "status:Done"),
        ("Not done", "TABLE_LAYOUT", "-status:Done"),
    ]
    field = FIELD.lower().replace(" ", "-")
    views += [(name, "BOARD_LAYOUT", f'{field}:"{name}"') for name in milestones]
    return views


def make_views(project, milestones):
    """Makes the views that are missing and puts right the others of these names."""
    found = graphql(
        "query($project: ID!) { node(id: $project) { ... on ProjectV2 {"
        " views(first: 100) { nodes { id name layout filter } } } } }",
        project=project["id"],
    )
    views = {view["name"]: view for view in found["node"]["views"]["nodes"]}
    made = changed = 0
    for name, layout, wanted in wanted_views(milestones):
        view = views.get(name)
        if view is None:
            created = graphql(
                "mutation($project: ID!, $name: String!, $layout: ProjectV2ViewLayout!) {"
                " createProjectV2View(input: {projectId: $project, name: $name,"
                " layout: $layout}) { projectV2View { id layout filter } } }",
                project=project["id"], name=name, layout=layout,
            )
            time.sleep(PAUSE)
            view = created["createProjectV2View"]["projectV2View"]
            made += 1
        if view["filter"] != wanted or view["layout"] != layout:
            graphql(
                "mutation($view: ID!, $filter: String!, $layout: ProjectV2ViewLayout!) {"
                " updateProjectV2View(input: {viewId: $view, filter: $filter,"
                " layout: $layout}) { projectV2View { id } } }",
                view=view["id"], filter=wanted, layout=layout,
            )
            time.sleep(PAUSE)
            changed += 1
    print(f"views: made {made} and set {changed}")


def summary(milestones, tasks):
    """What is done and what is not, by milestone, as a table."""
    lines = [
        "Counted from PLAN.md.",
        "",
        "| Milestone | Done | In progress | Not started |",
        "|---|---|---|---|",
    ]
    for milestone in [*milestones, None]:
        mine = [t["status"] for t in tasks if milestone in (None, t["milestone"])]
        counts = (mine.count(s) for s in ("Done", "In Progress", "Todo"))
        name = milestone or "**All**"
        lines.append(f"| {name} | " + " | ".join(map(str, counts)) + " |")
    return "\n".join(lines)


def record_status(project, milestones, tasks):
    """Posts a status update of the project, unless the last one says the same."""
    body = summary(milestones, tasks)
    found = graphql(
        "query($project: ID!) { node(id: $project) { ... on ProjectV2 {"
        " statusUpdates(first: 1, orderBy: {field: CREATED_AT, direction: DESC})"
        " { nodes { body } } } } }",
        project=project["id"],
    )
    last = found["node"]["statusUpdates"]["nodes"]
    if last and last[0]["body"].strip() == body.strip():
        print("status: unchanged since the last update")
        return
    graphql(
        "mutation($project: ID!, $body: String!) { createProjectV2StatusUpdate("
        "input: {projectId: $project, body: $body}) { statusUpdate { id } } }",
        project=project["id"], body=body,
    )
    print("status: posted an update")


def sync(title, milestones, tasks, items=True):
    project = find_project(title)
    make_views(project, milestones)
    record_status(project, milestones, tasks)
    if not items:
        return
    number = project["number"]
    fields, options = find_fields(number, milestones)
    listed = gh_json(
        "project", "item-list", str(number), "--owner", "@me", "--limit", "2000"
    )
    # gh names a field's value after the field, with its first letter small.
    milestone_key = FIELD[0].lower() + FIELD[1:]
    present = {
        (item.get(milestone_key), item["content"]["title"]): item
        for item in listed["items"]
    }
    made = changed = 0
    for task in tasks:
        item = present.pop((task["milestone"], task["title"]), None)
        # One whose milestone was never set, as when a run was cut short.
        item = item or present.pop((None, task["title"]), None)
        if item is None:
            created = change(
                "project", "item-create", str(number), "--owner", "@me",
                "--title", task["title"], "--body", task["body"], "--format", "json",
            )
            item = {"id": json.loads(created)["id"]}
            made += 1
        for name, value, key in (
            (FIELD, task["milestone"], milestone_key),
            ("Status", task["status"], "status"),
        ):
            if item.get(key) != value:
                change(
                    "project", "item-edit", "--id", item["id"],
                    "--project-id", project["id"], "--field-id", fields[name],
                    "--single-select-option-id", options[name][value],
                )
                changed += 1
    print(f"{project['url']}: made {made} items and set {changed} values")
    if present:
        print("in the project but not in the plan (remove them there if they are gone):")
        for milestone, name in present:
            print(f"  {milestone}: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--dry-run", action="store_true", help="say what the plan holds")
    parser.add_argument(
        "--no-items", action="store_true", help="only the views and the status update"
    )
    parser.add_argument("--title", default="Vyne Project", help="the project's name")
    arguments = parser.parse_args()
    milestones, tasks = read_plan((ROOT / "PLAN.md").read_text())
    if arguments.dry_run:
        for milestone in milestones:
            mine = [task["status"] for task in tasks if task["milestone"] == milestone]
            counts = {s: mine.count(s) for s in ("Done", "In Progress", "Todo")}
            print(f"{milestone}: {counts}")
        print(f"{len(tasks)} tasks in {len(milestones)} milestones")
        print(f"{len(wanted_views(milestones))} views, and this status:\n")
        print(summary(milestones, tasks))
        return
    sync(arguments.title, milestones, tasks, not arguments.no_items)


if __name__ == "__main__":
    main()
