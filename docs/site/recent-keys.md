# Recent keys

`C-h l` (`view-recent-keys`) opens the buffer `*Recent keys*`: the last 300 keys you
pressed, a line for each command they ran, with the keys as written for
[`bind-key`](keys.md) and the name of the command, the latest at the bottom.

```
C-x 3                    split-window-right
o                        self-insert-command
C-h l                    view-recent-keys
```

The buffer follows as you press keys, including those you press in it, and it stays at the
end if you were there. It is read-only, in `recent-keys-mode`; `C-x k` closes it as it does
any buffer. Use it to find out which command a key ran, or which key you
pressed by mistake.

- A key that nothing is bound to is shown as `undefined`.
- Keys typed into a password prompt are not kept, nor are those a script feeds with
  `feed-keys!`.
- A script reads the same list with `(recent-keys cx)`.
