# botmon

Botmon is a terminal dashboard for macOS. Compare memory and CPU use across
Codex, Claude Code, OpenCode and other coding agents. When usage spikes,
you can see which agents and helpers were running.

![Botmon dashboard with memory by tool, process count and agent CPU on a shared timeline](docs/botmon.png)

*Demo with simulated readings for a 32 GiB Mac.*

> [!TIP]
> **Press <kbd>Tab</kbd> to switch charts in the overview.**
>
> From the opening chart, press it **once for CPU** or **twice for process count**.
>
> <kbd>1</kbd> Memory → <kbd>2</kbd> CPU → <kbd>3</kbd> Processes → <kbd>4</kbd> GPU → <kbd>5</kbd> Compression → <kbd>6</kbd> Decompression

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

The bottom row of chart names highlights the active chart. Press its number
to jump straight to it, or use <kbd>Tab</kbd> to cycle through all six.

| In the overview | What it does |
|---|---|
| <kbd>1</kbd>–<kbd>6</kbd> | Select a chart in the order shown above |
| <kbd>←</kbd> <kbd>→</kbd> or <kbd>Tab</kbd> | Cycle through charts on the overview |
| <kbd>t</kbd> | Open the process tree and inspect peaks |
| <kbd>x</kbd> | Show or hide live Rex and Herdr context beside agents |
| <kbd>O</kbd> (Shift + o) | Inspect potential orphans |
| <kbd>o</kbd> | Show or hide trends on the memory chart |
| <kbd>r</kbd> | Switch between memory footprint and resident memory (RSS) |
| <kbd>e</kbd> | Expand the chart or restore the tables |
| <kbd>↑</kbd> <kbd>↓</kbd> | Switch all three charts between All harnesses and one tool |
| <kbd>Shift</kbd> + <kbd>↑</kbd> <kbd>↓</kbd> or <kbd>j</kbd> <kbd>k</kbd> | Move through the process tree |
| <kbd>PgUp</kbd> <kbd>PgDn</kbd> | Page through the selected harness’s process tree |
| <kbd>Enter</kbd> | Inspect the highlighted agent or helper |
| <kbd>←</kbd> | Go back one level when inspecting processes |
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

Botmon opens on **All harnesses** for the last 30 minutes. Press <kbd>↓</kbd>
to focus on one harness. Press <kbd>↑</kbd> to return to **All harnesses** at
the top of the list. The three charts and process tree follow your selection.

| Line | What it measures |
| --- | --- |
| Memory | Total footprint in white, or the selected harness in its table color |
| Gold | Number of processes, including helpers |
| Green | Agent CPU usage, where 100% means one fully occupied core |

**Host CPU** in the header measures the whole Mac on a 0–100% scale.
Agent CPU can exceed 100% when several cores are busy.

If memory climbs while the gold line stays flat, check which processes grew.
If both climb together, look for new agents or helpers. Press <kbd>2</kbd>
for a larger CPU chart or <kbd>3</kbd> for process count.

On short screens, the gold line shares the memory chart and uses the right
scale. Press <kbd>e</kbd> to expand the charts.

**Pressure** tells you how well the whole Mac is handling memory demand.
**Comp** is the amount of RAM holding compressed data. A large number alone
doesn't tell you whether your Mac is slowing down. Use <kbd>5</kbd> and <kbd>6</kbd>
to check compression and decompression rates. Wider windows show swap rates
beside the memory totals.

## Investigate a spike

1. **Pause the chart.** Press <kbd>t</kbd> for the process tree, then <kbd>Space</kbd> to pause.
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

## What is each agent doing?

Select a harness with <kbd>↑</kbd> or <kbd>↓</kbd>. Its process tree appears
below Orche-Plexers when space allows. Each row shows the resources used by
that process alone. Hold <kbd>Shift</kbd> and use the arrows to highlight
a process, or use <kbd>j</kbd> and <kbd>k</kbd>. Press <kbd>Enter</kbd>
to inspect it and <kbd>Esc</kbd> to return to the overview.

Live task labels appear beside agent names by default. Press <kbd>x</kbd>
to hide them or show them again.

| Example | What it means |
|---|---|
| `Codex 1012 [Rex · working · retry tests]` | Rex reports the agent is working. “retry tests” is the tab name. |
| `Claude 1013 [Herdr · folder payments]` | The agent runs under Herdr Desktop in a folder named “payments”. |

Botmon matches a Rex tab to its foreground process using the local `rex`
CLI. The status appears when the agent reports one. If the tab cannot
be matched, Botmon shows the working folder when available. This also
works for Herdr Desktop and agents running outside a multiplexer. Only
the last folder name appears. Your home directory appears as `~`.

For screen sharing, start with `botmon --no-context` to keep private tab
and folder names hidden. Labels disappear when paused and never go into history.

## Potential orphans

An amber warning means a process has stayed detached for at least five
minutes. Press <kbd>Shift</kbd> + <kbd>O</kbd> to see its former owner,
when Botmon first noticed the change, and its CPU and memory use.
Use <kbd>↑</kbd> and <kbd>↓</kbd> to inspect rows and <kbd>Esc</kbd> to return.

Botmon watches for helpers that outlive their harness and terminal agents
that outlive their launcher. The collector must have seen the relationship
before it disappeared. A process already running under macOS’s launchd
when tracking begins cannot qualify on that evidence alone.

**Detached** groups previously owned helpers. Their memory stays in the
totals, including during the grace period. The warning shows how much of
the total belongs to flagged processes. Background jobs can be intentional,
and Botmon never stops them.

Tracking starts with the updated collector and resets when it restarts.
Older readings have no ownership data. When paused, the list reflects the
selected reading. A short-lived alert may fall between retained readings.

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
