# Hermes

Use the root of a trusted Git checkout as the destination. Hermes looks for the nearest ancestor with a `.git` file or directory, including worktrees and submodules. From the portable package, preview the copy and check the path before installing.

```sh
./bin/numera-comic-builder install-skills --source . --client hermes --project "/path/to/repository" --dry-run
./bin/numera-comic-builder install-skills --source . --client hermes --project "/path/to/repository"
```

Open a session in that repository and review the project trust prompt. Check that Hermes lists the five comic skills. The installer copies files into `.hermes/skills/` and leaves trust decisions to you.

## Outside Git

Create a dedicated directory outside the portable package. Use the same two commands with that existing directory as `--project`. Set [`skills.external_dirs`](https://hermesagent.com/docs/user-guide/features/skills) to the absolute path of the resulting copy, for example `/path/to/workspace/.hermes/skills`. This setting applies across sessions using that Hermes profile.

Hermes can edit or delete files in writable external directories. Keep the package's own `skills/` directory out of this setting. If you want to refresh the copy later, save your local changes first. Choose one discovery route per project and keep the portable executable available for CLI steps.
