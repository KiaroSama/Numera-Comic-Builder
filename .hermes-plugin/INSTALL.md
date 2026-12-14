# Hermes

Use the root of a trusted Git checkout as the destination. Hermes looks for the nearest ancestor with a `.git` file or directory, including worktrees and submodules. From the portable package, preview the copy and check the path before installing.

```sh
./bin/numera-comic-builder install-skills --source . --client hermes --project "/path/to/repository" --dry-run
./bin/numera-comic-builder install-skills --source . --client hermes --project "/path/to/repository"
```

Open a session in that repository and review the project trust prompt. Check that Hermes lists the five comic skills. The installer copies files into `.hermes/skills/` and leaves trust decisions to you.

## Outside Git

Create a dedicated directory outside the portable package. Use the same two commands with that existing directory as `--project`. Set [`skills.external_dirs`](https://hermesagent.com/docs/user-guide/features/skills) to the absolute path of the resulting copy, for example `/path/to/workspace/.hermes/skills`. This setting applies across sessions using that Hermes profile.

Hermes can edit or delete files in writable external directories. Keep the package's own `skills/` directory out of this setting. Choose one discovery route per project and keep the portable executable available for CLI steps.

## Refresh an existing copy

Even a dry run stops at the first skill folder that differs from the package. Close sessions using the copy. Compare the files, then move each conflicting skill folder you own to a fresh backup directory outside all skill search paths. Keep unrelated folders in place. For a shared or linked destination, choose a separate workspace instead.

Repeat the preview until it succeeds. Check the destination, run the install command and compare the fresh copy with your backup before reapplying any edits. Keep the backup until you have verified the updated skills in a new session.
