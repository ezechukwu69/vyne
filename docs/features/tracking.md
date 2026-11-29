# Tracking tasks

[PLAN.md](../../PLAN.md) holds the tasks and decides what they are. A GitHub project
shows the same tasks as a board or table, filled by a script:

```sh
gh auth refresh -h github.com -s project   # once, to let gh change projects
python3 -I scripts/sync-project.py --dry-run
python3 -I scripts/sync-project.py
```

If `GITHUB_TOKEN` is set, `gh` uses it instead of the sign-in you refreshed. If that
token lacks the scope, run the script as `env -u GITHUB_TOKEN python3 -I ...`.

| In the project | Comes from |
|---|---|
| An item | A `- [ ]` or `- [x]` line under a milestone in PLAN.md |
| Its title | The item's first words, before any note of progress |
| `Plan milestone` | The `### Mnn` heading it is under; a part of M26 is named in the title |
| `Status` | **Done** if ticked, **In Progress** if it says `(done: ...)` or `not yet:`, else **Todo** |
| Views | **Done** and **Not done** tables, and a board for each milestone with its tasks in a column for each status |
| Status updates | A table of how many tasks of each milestone are done, in progress and not started, posted when the counts change |

The script fills the project named `Vyne Project` (or the one `--title` names). If there
is none it makes one, private as GitHub makes them, and links it to the repository. Items are drafts of the project, not issues, so filling
it notifies nobody. Run it again after changing PLAN.md.

`--no-items` makes only the views and the status update.

## Limits

- A view's filter and layout are put back to what the script gives them. Views of other
  names are left alone.
- It goes one way. What is changed in the project alone is overwritten (status and
  milestone) or kept without effect (everything else).
- An item whose first words are reworded, or that is removed, is not removed from the
  project: the script lists it, and a reworded one is added anew.
- An item's body is written when the item is made, and not updated.
- A milestone added to the plan must be added to the field's options by hand.
- The first run makes some 660 changes, paced for GitHub's limits, and takes about
  ten minutes.
