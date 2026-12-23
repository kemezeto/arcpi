# ArcPi Performance Baseline

- Recorded at: 2026-12-22 23:18:09
- Binary: E:\ai\arcpi\target\debug\arcpi.exe

| Metric | Result |
| --- | --- |
| Cold start --smoke-exit (3 runs avg) | 37.8 ms |
| Cold start min / max | 29.3 / 51.9 ms |
| Database size | 139,264 bytes |
| WAL size | 0 bytes |
| 500-session palette filter test | 3,879 ms |

> Streaming latency and 4-pane streaming frame rate require manual GUI observation; this script provides a repeatable cold-start and core query baseline.
