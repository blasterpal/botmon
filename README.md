# botmon

Track CPU, memory and process counts for Codex, Claude Code, OpenCode
and other coding agents on macOS. Compare live usage with up to 30 days
of local history and inspect the helpers running under each agent.

![Botmon showing memory by harness and a gold process-count line on a 32 GiB Mac](docs/botmon.png)

*Demo data for a 32 GiB Mac. The bars show memory by harness and the gold
line tracks process count over the same 30 minutes.*

**ChatGPT (OpenAI) wrote the code and tests for both the original Python
implementation and the Rust port.** Hank Beaver directed the product,
tested the dashboard and provided feedback.

## Install on Apple Silicon with Homebrew

The tap lives in this repository. Homebrew installs the compiled binary.
It needs no Rust, Python or Node runtime. Review the [formula](Formula/botmon.rb)
before trusting it. On older versions of Homebrew without `brew trust`,
skip that line.

```sh
brew tap blasterpal/botmon https://github.com/blasterpal/botmon.git
brew trust --formula blasterpal/botmon/botmon
brew install botmon
brew services start botmon
botmon
```

The service starts now and at login. Run it as your own user without
`sudo`. It records a local sample every ten seconds, even when the
dashboard is closed. Only one collector can run at a time.

| Command | Effect |
|---|---|
| `brew services info botmon` | Check whether the collector is running |
| `brew services stop botmon` | Stop collection and disable startup at login |
| `botmon collect` | Collect in the foreground instead of running a service |
| `brew update && brew upgrade botmon` | Update the installed binary |
| `brew services restart botmon` | Load the new collector after a service upgrade |
| `brew uninstall botmon` | Remove the program after stopping the service. Local history remains |

## Build from source

On macOS with Rust stable and Xcode Command Line Tools, run
`cargo install --path . --locked`. Run `botmon collect` in one terminal
and `botmon` in another. Skip the foreground collector if a service is
already running.

Use a UTF-8 terminal at least 48 columns by 14 rows. Press **q** to close
the viewer. **Ctrl-C** in the collector stops new samples.

## Navigate the dashboard

The dashboard opens on a rolling 30-minute window. The selected interval
and local start and end times sit above the chart. **Tab** cycles through
memory, agent CPU, process count, host GPU, compression and decompression. **r** switches
between physical footprint and RSS. Press **e** to expand or restore.

Use ↑ and ↓ to select a harness. Press → or Enter to
inspect it. In a harness, select a root and press → again to see its
processes. Press ← to retrace your steps or Esc to return to the overview.

| Key | Action |
|---|---|
| + / - | Widen or narrow the interval without changing live or paused state |
| [ / ] | Move a full window back or forward. Moving back pauses the display |
| Space | Pause or resume. Collection continues |
| L | Return to the latest readings at the chosen range |
| , / . | Step one displayed reading while paused |
| ? | Browse help with the arrow keys |

Additional shortcuts are **1** for overview, **2** for comparison, **3** for
memory diagnostics and **4** for process details.
The overview caps the chart area on large terminals. Expand for more detail.
Small terminals scroll selected rows into view.

## Read process counts

The overview overlays a gold process-count line on both Footprint and RSS.
Read memory on the left and processes on the right. Press **o** to hide
or restore the line. It rounds the underlying bar to the nearest full
terminal cell where the two overlap. Missing observations leave gaps.
Each column shows the highest memory and process readings independently.
Their peaks can occur at different moments within the column. The table
shows the actual values at the selected reading.

Press **Tab** twice from memory to see the stacked Processes chart.
**Procs** counts the harness roots and their observed descendants once.
**Procs/Root** divides this count by the roots at the cursor. One root may
serve multiple conversations. Unattributed helpers and workspace processes
are excluded. **Avg** counts a harness as zero when absent, skips missing
observations and weights summaries by the number of underlying readings.
**~Avg** is a preview. Pause to finish scanning long intervals. On narrow
screens, the Processes chart replaces memory and CPU columns with count
statistics. Each bar shows the composition at the combined process peak.

## Read memory pressure

The process view starts on **All harnesses**, sorted by RSS. The top line of totals
combines recognized roots and their descendants once, excluding Unattributed.
Press **a** to switch between combined charts and the highlighted row.
The totals stay visible as you drill down. Historical totals refer to the cursor.

**Foot** sums the macOS physical footprint charged to each tracked process.
RSS includes shared pages and can exceed physical RAM. Neither sum is a
measurement of system pressure. Use the macOS **Pressure** level alongside
installed RAM, space occupied by the compressor (Comp), swap space in use,
and swap-in and swap-out rates. Swap already in use can remain high after
activity subsides. Rates count uncompressed page bytes per second, not disk
throughput. The first reading has no rate. Older samples lack these counters.

Use at least 73 columns and 18 rows for all host metrics and the pressure
chart. The axis uses local clock times through 24h and dates for longer ranges.
In **?** help, use left and right to page between topics.

## Find an expensive helper

1. Press **4**. Select a harness with ↑ or ↓. Press Enter to see roots, then Enter again
   to see the root and all descendants. Left returns one level.
2. Press **m** to sort by resident memory or **c** for CPU. The graphs follow
   the highlighted row. GPU always covers the host.
3. Press **Space** to pause. Process details include exited processes
   and show peaks. An asterisk marks processes present at the cursor.
4. Select 5m, 30m, 1h, 6h, 12h, 1d, 7d or 30d with **+** and **-**.
   For intervals longer than 30 minutes, live charts show a sampled preview.
   Pause to scan retained readings in small batches. Once complete, use
   **m** or **c** to select the sort metric and **p** to open five minutes
   around its observed peak. A one-sample process may only have memory data.

## Reading the numbers

1. Host CPU measures utilization across the entire Mac. Agent CPU measures user and system time between observations. One busy core is
   100%. New processes need two readings. A tilde marks partial sums.
   Overview columns use the composition at the largest simultaneous total
   in that interval. Missing counters can leave gaps. Summed RSS can count shared pages more than once.
2. The GPU reading is the highest IOAccelerator Device Utilization percentage
   reported by IOKit. The chart uses a fixed 0–100% scale. Its max label shows
   the highest observed reading or n/a. Per-process GPU is unavailable.
3. Each recognized executable starts a root identified by PID and start time.
   Nested harnesses own their own descendants. A root can serve multiple chats.
   Generic interpreters can hide harnesses and MCP roles. Name matches are
   heuristics. Unknown children display as Other process. Unattributed includes
   detached descendants and recognized standalone MCP servers. Shared clients
   cannot be determined. Unrelated Node processes are excluded.
4. Ten-second snapshots can miss short jobs. No backfill. Blank bins indicate
   missing readings in the displayed series. The 1h and longer views start with
   a preview of up to 360 high-total-CPU samples plus the latest reading.
   While paused the viewer scans retained snapshots in small batches. Completed tables
   include short-lived processes and independent CPU and RSS maxima. Group
   peaks use concurrent totals. The time cursor still steps through preview
   samples. Charts add the selected row’s peaks and host GPU and pressure peaks, so
   intermediate activity can be absent. Use 5m or 30m for every retained reading in the window.
   The viewer keeps one peak record per harness, root and process within
   its scope. If the scan fails or exceeds 50,000 records, the table stays
   marked as an incomplete preview.

## Local history

The collector uses libproc without reading arguments or environment variables.
Only fixed process labels, numeric identities, ancestry, timestamps and metrics
enter SQLite under `~/Library/Application Support/agent-top` (directory 0700,
database 0600). Collection keeps ten-second readings for one day, minute summaries
through day seven, and five-minute summaries through day thirty. Each
summary keeps the last snapshot, weighted sums and counts by metric,
concurrent peak compositions and CPU/RSS peaks for process drilldown.
Older cursor times refer to the final reading in a bucket. A window
includes buckets by their ending time, so boundary values can include
earlier observations. Expired data is deleted automatically while collecting.
History can be shorter under disk pressure
(1 GiB database limit with default 4 KiB pages). Stopped collectors retain
the file. The viewer hides expired records. The monitor sends no telemetry.

Run `cargo test --locked` for the Rust tests. On macOS,
`cargo test --release --locked -- --include-ignored` also checks the live
counters.

## What macOS exposes

Native OpenCode, Claude and Codex are recognized by executable name.
Plugins running inside a harness contribute to its process totals. Separate
plugin and MCP processes count when they are visible descendants.
A native Claude binary may have only a version number as its process name.
For numeric version names the sampler checks the executable suffix
`/claude/versions/<same version>` in memory and discards the path.
Known executable names such as github-mcp-server, playwright-mcp and
chrome-devtools-mcp get specific labels. A Node-hosted MCP script, a CLI
script and unrelated JavaScript can all appear as exactly node. The script
name is not a separate libproc field. Reading argv could expose inline
code, prompts or credentials. Such children appear as Node under their
observed root. Standalone Node scripts cannot be identified reliably.

## Orche-Plexers

Tools that manage terminals, agents, or both. The harness overview shows
the physical footprint of recognized Rex, Herdr, T3 Code and Orca processes
at the cursor and their average for the selected window. Averages use
complete observations when that workspace was running. A tilde marks a
preview. Pause to scan the window. On small screens, scroll past the
harnesses to reveal additional Orche-Plexers.
Agent totals exclude this overhead. The sampler matches known executable
names and checks the application bundle for Orca. It does not charge every
terminal child to the workspace. Generic runtimes can hide workspace costs.
