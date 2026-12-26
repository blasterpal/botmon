# botmon

Botmon is a terminal dashboard for macOS. Compare memory and CPU use across
Codex, Claude Code, OpenCode and other coding agents. When usage spikes,
you can see which agents and helpers were running.

![Botmon dashboard with memory usage by tool and a gold line showing process count](docs/botmon.png)

*Demo with simulated readings for a 32 GiB Mac.*

## Install on Apple Silicon with Homebrew

Review the [Homebrew formula](Formula/botmon.rb), then run these commands
in Terminal. If your version of Homebrew doesn't have `brew trust`, skip that line.

```sh
brew tap blasterpal/botmon https://github.com/blasterpal/botmon.git
brew trust --formula blasterpal/botmon/botmon
brew install botmon
brew services start botmon
botmon
```

The background service records a reading every 10 seconds and starts at login.
Press **q** to close the dashboard. Collection continues. Run `botmon` to reopen it.

## Read the dashboard

The dashboard opens with the last 30 minutes of activity. Read the **colored
bars** against the left scale for memory by tool. The **gold line** tracks
process count on the right scale. Press **o** to toggle it or **Tab** to
switch charts.

If memory climbs while the line stays flat, check which processes grew.
If both climb together, look for new agents or helpers.

**Pressure** tells you how well the whole Mac is handling memory demand.
**Comp** is the amount of RAM holding compressed data. A large number alone
doesn't tell you whether your Mac is slowing down. Press **3** to see how
quickly macOS is compressing data or moving it to disk.

## Investigate a spike

1. Press **4** for processes. Use `+` or `-` to change the time range
   and `[` or `]` to move through history.
2. Press **Space** if you're still live. For ranges over 30 minutes, wait
   for the scan to finish so you can see processes that have already exited.
3. Press **m** to sort by memory or **c** for CPU. Select a tool with **↑ ↓**,
   then press **Enter** to see its instances. Select one and press
   **Enter** again to see its helpers.
4. Select a process and press **p** to zoom in on its peak.

Press **←** to go back one level, **Esc** for the overview, **L** for live
readings or **?** for all shortcuts.

## What gets counted?

Agent totals include the helper processes Botmon can trace to each tool,
including MCP servers. Some appear simply as **Node** or **Python**.
Jobs that finish between readings can be missed.

The **Orche-Plexers** section shows how much memory Rex, Herdr, T3 Code
and Orca use. Their memory is separate from the agent totals.

## Privacy and history

Botmon keeps up to 30 days of history on your Mac in
`~/Library/Application Support/agent-top`. It doesn't read prompts,
command-line arguments or environment variables from monitored processes.
It sends no telemetry.

<details>
<summary>Update, stop or uninstall Botmon</summary>

### Update

```sh
brew update
brew upgrade botmon
brew services restart botmon
```

### Manage collection

| To… | Run |
|---|---|
| Check if Botmon is recording | `brew services info botmon` |
| Stop recording and disable startup at login | `brew services stop botmon` |
| Resume recording and enable startup at login | `brew services start botmon` |
| Uninstall after stopping the service | `brew uninstall botmon` |

Uninstalling leaves your history on disk.

</details>

---

Built by Hank Beaver and Codex.
