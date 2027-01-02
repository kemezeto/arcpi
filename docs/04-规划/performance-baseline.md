# ArcPi Performance Baseline

- Recorded at: 2027-01-02 17:35:07
- Binary: E:\ai\arcpi\target\debug\arcpi.exe

| Metric | Result |
| --- | --- |
| Cold start --smoke-exit (3 runs avg) | 39.6 ms |
| Cold start min / max | 37.6 / 43.2 ms |
| Database size | 1,650,688 bytes |
| WAL size | 0 bytes |
| 500-session palette filter test | 3,039 ms |

> Streaming latency and 4-pane streaming frame rate require manual GUI observation; this script provides a repeatable cold-start and core query baseline.
