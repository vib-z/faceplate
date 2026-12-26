# Set up Faceplate

These steps are for a coding agent, such as Claude Code or Codex. The person who sent you here wants Faceplate on this computer, and wants you to do the work.

Faceplate is a free terminal app for boards that a person and an agent share. The person sees a board as a picture. You read the same board as JSON. One board works straight away: it shows every Claude Code and Codex job on the computer, and which ones need the person.

Faceplate runs on macOS and Linux. The code is at https://github.com/vib-z/faceplate, under the MIT licence.

## Before you start

- Do the steps in order. Skip a step that is already done.
- Ask for permission the way you always do. If a command fails or is refused, stop, say what happened and let the person decide.
- Do not use `sudo`. Do not install a package manager.
- Do not run `faceplate agents` without `--demo`. It reads the person's own jobs, and those can show private text. Leave that command to them.

## 1. Check the computer

Run `uname -s`. `Darwin` means macOS. For anything other than `Darwin` or `Linux`, say that Faceplate does not run there, and stop.

## 2. Install the app

Run `command -v faceplate`. If it prints a path, go to step 3.

On macOS:

```sh
brew install vib-z/tap/faceplate
```

If `brew` is missing, tell the person that Homebrew comes from https://brew.sh, and stop. Do not use the Linux command on macOS. It skips its checksum check there.

On Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vib-z/faceplate/releases/latest/download/faceplate-installer.sh | sh
```

If `faceplate` is still not found, use the full path that the installer printed, and tell the person to open a new terminal.

## 3. Check that it works

```sh
faceplate --json agents --demo
```

It prints JSON about made-up jobs, and reads none of the person's files. This is how you read any board.

## 4. Learn to make boards

In Claude Code, add the plugin. It holds one skill, which teaches you to build, check and read boards.

```sh
claude plugin marketplace add vib-z/faceplate
claude plugin install faceplate@faceplate
```

The skill is there from the next session. In any other agent, install nothing. Read this file when the person asks for a board: https://raw.githubusercontent.com/vib-z/faceplate/main/plugins/faceplate/skills/faceplate/SKILL.md

## 5. Tell the person

Keep it short, and use everyday words:

- what you installed
- that `faceplate agents` shows their own jobs, and `q` closes it
- that `faceplate agents --demo` shows made-up jobs, if they want a look first
- that you can set up a board for them, such as pull requests, sales or their day, and that you can read it too

The ready-made boards are listed at https://github.com/vib-z/faceplate/blob/main/docs/RECIPES.md. Some use an online service, and then the person picks which account to connect.

A board gives you no new permissions. Its buttons are for the person, so never press one for them.
