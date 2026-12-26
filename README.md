# botmon

Botmon is a terminal dashboard for macOS. Compare memory and CPU use across
Codex, Claude Code, OpenCode and other coding agents. When usage spikes,
you can see which agents and helpers were running.

![Botmon dashboard with memory usage by tool and a gold line showing process count](docs/botmon.png)

*Demo with simulated readings for a 32 GiB Mac.*

> [!TIP]
> **Press <kbd>Tab</kbd> to switch charts in the overview.**
>
> From the opening chart, press it **once for CPU** or **twice for process count**.
>
> **Memory** → **Agent CPU** → **Processes** → **Host GPU** → **Compress/s** → **Decompress/s** → **Memory**

[Install](#install-on-apple-silicon-with-homebrew) · [Keyboard shortcuts](#keyboard-shortcuts) · [Investigate a spike](#investigate-a-spike)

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
Run `botmon` any time to reopen the dashboard.

## Keyboard shortcuts

<kbd>1</kbd> Overview · <kbd>2</kbd> Compare agents · <kbd>3</kbd> Memory pressure · <kbd>4</kbd> Processes

| In the overview | What it does |
|---|---|
| <kbd>Tab</kbd> | Switch to the next chart |
| <kbd>o</kbd> | Show or hide the gold process line on memory charts |
| <kbd>r</kbd> | Switch between memory footprint and resident memory (RSS) |
| <kbd>e</kbd> | Expand the chart or restore the tables |
| <kbd>↑</kbd> <kbd>↓</kbd> | Select a tool, agent or helper |
| <kbd>→</kbd> or <kbd>Enter</kbd> | Open the selected tool or agent |
| <kbd>←</kbd> | Go back one level |
| <kbd>Esc</kbd> | Return to the overview |
| <kbd>?</kbd> | Open help |
| <kbd>q</kbd> | Close the dashboard and keep recording |

| History | What it does |
|---|---|
| <kbd>Space</kbd> | Pause or resume the live view |
| <kbd>+</kbd> <kbd>-</kbd> | Widen or narrow the time range, from 5 minutes to 30 days |
| <kbd>[</kbd> <kbd>]</kbd> | Move back or forward one full time range |
| <kbd>,</kbd> <kbd>.</kbd> | Step back or forward one reading |
| <kbd>L</kbd> | Jump to the latest readings |

## Read the dashboard

The dashboard opens with the last 30 minutes of activity. Read the **colored
bars** against the left scale for memory by tool. The **gold line** tracks
process count on the right scale.

If memory climbs while the line stays flat, check which processes grew.
If both climb together, look for new agents or helpers.

**Pressure** tells you how well the whole Mac is handling memory demand.
**Comp** is the amount of RAM holding compressed data. A large number alone
doesn't tell you whether your Mac is slowing down. Press <kbd>3</kbd> to see how
quickly macOS is compressing data or moving it to disk.

## Investigate a spike

1. **Pause the chart.** Press <kbd>4</kbd> for processes, then <kbd>Space</kbd> to pause.
   Use <kbd>[</kbd> to look further back. For ranges over 30 minutes, let the
   scan finish to include processes that have already exited.
2. **Choose what to sort by.** Press <kbd>m</kbd> for memory or <kbd>c</kbd> for CPU.
3. **Follow the process tree.** Use <kbd>↑</kbd> <kbd>↓</kbd> to select a row at each level.

   **Tool** → <kbd>Enter</kbd> → **Agent** → <kbd>Enter</kbd> → **Helpers**

4. **Zoom in.** Select a process and press <kbd>p</kbd> to see five minutes around its peak.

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
