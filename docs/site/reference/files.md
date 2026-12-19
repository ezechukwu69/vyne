<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: files

## `add-remote-method!`

```scheme
(add-remote-method! name argv)
```

Add a way to reach files by name, as /NAME:user@host:/path: argv is a command line of this machine that is given a POSIX script as one more argument, with {host} and {user} in its words replaced by the name's ({user} is root if the name has none). ssh and tailscale are built in.

Example:

```scheme
(add-remote-method! "sudo" (list "sudo" "-n" "-u" "{user}" "sh" "-c"))
```

## `apply-file-changes`

```scheme
(apply-file-changes number changes)
```

Make changes to the files of a listing, as check-file-changes describes them, and return a list of each name and what went wrong with it, empty if nothing did. Deleting is for good, and removes a directory with everything in it. Nothing is written over. Only the latest listing of a directory can be applied, and only once; no changes do nothing. It changes the disk: call it in a task (see start-task!).

Example:

```scheme
(apply-file-changes (car (list-directory "/")) (list))
```

## `buffer-directory`

```scheme
(buffer-directory cx)
```

Return the directory of the buffer's file, ending with /. A buffer of no file is in its workspace's directory, or if that has none, in the folder the session's client was started in, and / without either.

Example:

```scheme
(buffer-directory cx)
```

## `check-file-changes`

```scheme
(check-file-changes number changes)
```

Return what stands in the way of changes to the files of a listing, as lists of a name, empty for the changes as a whole, and what is wrong. Each change is a list of move, copy, delete or create, a name, and the full path to move or copy to, which is empty for the other two. The name is in the listing, or for create is that of an empty file to make in the directory, or of a directory if it ends in /. Changes of one kind only can be made together. Nothing is changed.

Example:

```scheme
(check-file-changes (car (list-directory "/")) (list (list "delete" "no-such-name" "")))
```

## `default-directory`

```scheme
(default-directory cx)
```

Return the directory file names are asked in, ending with /: the one a directory listing shows, the one at the cursor in the explorer, and otherwise that of the buffer's file, as buffer-directory says.

Example:

```scheme
(default-directory cx)
```

## `discard-recovery!`

```scheme
(discard-recovery! cx)
```

Remove the text an earlier run kept for the buffer's file.

Example:

```scheme
(discard-recovery! cx)
```

## `ignored-entries`

```scheme
(ignored-entries number)
```

Return the names of a listing that the .gitignore files from the top of its repository down to it leave out, or none outside a repository. git's global excludes and .git/info/exclude are not read.

Example:

```scheme
(ignored-entries (car (list-directory "/")))
```

## `list-directory`

```scheme
(list-directory path)
```

Return a new listing of the directory at a full path, as a list of its number and of how many names it leaves out because they are not UTF-8. It reads the disk: call it in a task (see start-task!).

Example:

```scheme
(list-directory "/")
```

## `listing-entries`

```scheme
(listing-entries number)
```

Return the entries of a listing, by name, each as a list of: the name; file, directory, link or other; the mode as ls writes it; the size in bytes; the size said; how long ago it changed; where a link leads, or an empty string; and the name as one line can show it.

Example:

```scheme
(listing-entries (car (list-directory "/")))
```

## `listing-entry`

```scheme
(listing-entry number index)
```

Return the entry of a listing at an index counted from zero, as listing-entries gives it, or #f if there is none there.

Example:

```scheme
(listing-entry (car (list-directory "/")) 0)
```

## `local-history-list`

```scheme
(local-history-list path)
```

Return the snapshots of the file at a whole path, newest first, each as its stamp (the time it was taken, in milliseconds since 1970, as text), its size in bytes and its time as UTC text.

Example:

```scheme
(map car (local-history-list "/home/ada/notes.txt"))
```

## `local-history-read`

```scheme
(local-history-read path stamp)
```

Return the text of the snapshot of the file at a whole path that has a stamp, as local-history-list gives it, or an error if there is none.

Example:

```scheme
(map (lambda (one) (local-history-read "/home/ada/notes.txt" (car one))) (local-history-list "/home/ada/notes.txt"))
```

## `local-history-recent`

```scheme
(local-history-recent)
```

Return the files that have snapshots, the one saved last first, each as its whole path, the stamp, size and time of its newest snapshot, and how many snapshots it has.

Example:

```scheme
(map car (local-history-recent))
```

## `local-history-record!`

```scheme
(local-history-record! path text limit max-size at)
```

Keep text as the newest snapshot of the file at a whole path in local history, in the state directory, apart from Git. Nothing is kept for a file on another machine, for text the newest snapshot already is, or for text longer than max-size bytes; the oldest snapshots beyond limit are dropped. at is the time in milliseconds since 1970, or 0 for now. Return whether a snapshot was kept.

Example:

```scheme
(local-history-record! "/home/ada/notes.txt" "text" 50 1048576 0)
```

## `open-file!`

```scheme
(open-file! cx path)
```

Show the file at an absolute path in the window, after the command's edits and its other requests. If a command asks twice, the last one counts.

Example:

```scheme
(open-file! cx "/etc/hosts")
```

## `open-file-beside!`

```scheme
(open-file-beside! cx path)
```

As open-file!, for a command run in a panel or a popup: the file is shown in a window of code, one that shows it already before others, and the keyboard stays in the panel. show-at-line! applies to it. Elsewhere it is open-file!.

Example:

```scheme
(open-file-beside! cx "/etc/hosts")
```

## `planned-file-changes`

```scheme
(planned-file-changes listing changes)
```

Return what apply-file-changes would do to files with these changes to the listing of a number, as take-file-changes returns what was done.

Example:

```scheme
(planned-file-changes (car (list-directory "/")) (list))
```

## `recover!`

```scheme
(recover! cx)
```

Replace the buffer's text with the text an earlier run kept for its file and never saved, after the command's own edits. The file is not written.

Example:

```scheme
(recover! cx)
```

## `remote-host-remove!`

```scheme
(remote-host-remove! key)
```

Forget the host kept under key, as remote-saved-hosts gives it. Return #t, or #f if there was none.

Example:

```scheme
(remote-host-remove! "web")
```

## `remote-host-save!`

```scheme
(remote-host-save! key name transport user host port key-file)
```

Keep a host for remote:NAME in the place of the one kept under key ("" adds one), and return its key. transport is ssh or tailscale (tailscale ssh, which logs in as the tailnet allows and is given no key file); user, port and key-file may be "". An error says why it is refused: a name already used or not of letters, digits, . \_ and -, a host or user a command line could take for an option, a port that is not one, or no file at the key file's path. Nothing is connected.

Example:

```scheme
(remote-host-save! "" "web" "ssh" "deploy" "192.0.2.10" "22" "")
```

## `remote-key-remember!`

```scheme
(remote-key-remember! name key-file)
```

Keep the key file at a path (~/ is the home directory) for the machine of a remote name, in the hosts kept that reach it or as one with no name, so that ssh is given it with -i from then on. Return its whole path, or an error if no file is there. Only the path is kept, never the key or its passphrase.

Example:

```scheme
(with-handler (lambda (failure) (to-string failure)) (remote-key-remember! "/ssh:me@192.0.2.7:" "~/.ssh/id_ed25519"))
```

## `remote-key-wanted`

```scheme
(remote-key-wanted)
```

Return the remote name whose ssh login was refused for want of a key file, as the editor is told to ask for one (remote-key-ask), with the folder to look for keys in (~/.ssh/ as a whole path), and forget it; #f if none was.

Example:

```scheme
(remote-key-wanted)
```

## `remote-machine`

```scheme
(remote-machine place)
```

Return the machine a place is on, when it is another reached over ssh or tailscale ssh, as a list of its home there (/ssh:user@host#port:) and what its workspace is called: the name of the host kept for it, else user@host. Return #f for a place on this machine or of GitHub or GitLab. Nothing is connected.

Example:

```scheme
(remote-machine "/ssh:root@192.0.2.7#2222:/srv/app/")
```

## `remote-saved-hosts`

```scheme
(remote-saved-hosts)
```

Return the hosts kept, in the order they were added, each as a list of its key (its name, or for a key file remembered from a quick ssh: its place, /ssh:user@host#port:), name ("" for one remembered), transport (ssh or tailscale), user, host, port and key file, "" for those not set. They are kept in remote-hosts.json in the state directory, which holds no password or passphrase.

Example:

```scheme
(map cadr (remote-saved-hosts))
```

## `remote-target`

```scheme
(remote-target text)
```

Return the remote name that a place typed stands for: ssh:user@host, with :port or :path after it (a port given nowhere is the one remembered for that user and host); remote:NAME, a host kept, with :path after it if wanted; or /ssh:user@host as a file prompt makes it, with no path yet. Each is the home there unless a path is given. Return #f for any other text, which is a name already; an error if it names no machine or a host not kept. Nothing is connected.

Example:

```scheme
(remote-target "ssh:root@192.0.2.7:2222")
```

## `revert!`

```scheme
(revert! cx)
```

Read the buffer's file again and put what it holds in place of the text, after the command's own edits. Unsaved changes are replaced; undo brings them back. A text changed while the file is read is left as it is.

Example:

```scheme
(revert! cx)
```

## `revert-buffer-by-id!`

```scheme
(revert-buffer-by-id! cx id)
```

As revert!, for the buffer of a number, after the command's edits, with its other requests about buffers in the order made. Unsaved changes are replaced; ask first. A number no buffer had when the command began is an error.

Example:

```scheme
(let ([id (buffer-id cx "notes.txt")]) (if id (revert-buffer-by-id! cx id) #f))
```

## `save!`

```scheme
(save! cx)
```

Save the buffer to its file, after the command's own edits.

Example:

```scheme
(save! cx)
```

## `save-anyway!`

```scheme
(save-anyway! cx)
```

Save the buffer to its file, after the command's own edits, even if the file has changed on disk since it was read.

Example:

```scheme
(save-anyway! cx)
```

## `save-buffer-by-id!`

```scheme
(save-buffer-by-id! cx id)
```

Save the buffer of a number to its file if it has changes, after the command's edits, with its other requests about buffers in the order made. A number no buffer had when the command began is an error.

Example:

```scheme
(let ([id (buffer-id cx "notes.txt")]) (if id (save-buffer-by-id! cx id) #f))
```

## `show-at-line!`

```scheme
(show-at-line! cx line)
```

Put the cursor at the start of a line, counted from one, of what the command shows with display-buffer or opens with open-file!, once it is shown. A line past the end is the last. A command that shows and opens nothing is not moved.

Example:

```scheme
(begin (open-file! cx "/etc/hosts") (show-at-line! cx 2))
```

## `show-at-place!`

```scheme
(show-at-place! cx line column)
```

Like show-at-line!, but put the cursor this many bytes into the line, or at its end if it is shorter.

Example:

```scheme
(begin (open-file! cx "/etc/hosts") (show-at-place! cx 2 4))
```

## `take-file-changes`

```scheme
(take-file-changes)
```

Return what apply-file-changes has done to files since this was last asked, as lists of the path that was, empty for a new file, and the path that is, empty for a deleted one. Give them to tell-servers-of-files! so that language servers hear of them.

Example:

```scheme
(take-file-changes)
```

## `watch-directories!`

```scheme
(watch-directories! cx name paths)
```

Watch the directories at these full paths for the buffer of a name, in place of those it watched; none stops watching. When a file is added to one, removed from it or renamed, directory-changed-hook runs while a window shows the buffer, or when one next does, and hook-data gives the buffer's name and the directory. Changes to what is in a file are not told. The buffer must be there once the command's text has been set.

Example:

```scheme
(begin (set-buffer-text! cx "*list*" "") (watch-directories! cx "*list*" (list "/")))
```

## `write-file!`

```scheme
(write-file! cx path command)
```

Write the buffer to the file at an absolute path, after the command's edits, and have it visit that file and take its name once written. If there is a file there already, nothing is written: the command named is run instead, and command-data gives it a list of the file's true path. It may ask the user and then call write-file-anyway!. Nothing is written if another buffer visits that file.

Example:

```scheme
(write-file! cx "/tmp/notes" "write-file")
```

## `write-file-anyway!`

```scheme
(write-file-anyway! cx path)
```

Write the buffer to the file at an absolute path as write-file! does, replacing a file that is there.

Example:

```scheme
(write-file-anyway! cx "/tmp/notes")
```
