# POS2000 FDB Backup Statistics Exporter 0.24.2 (Rust)

A narrow, read-only exporter for POS2000 Firebird backups. It parses a
completed, unchanging backup file directly — no Firebird service, account,
or password is needed. It never modifies the input and never overwrites an
existing output.

- Input: a complete backup `.fdb`, a ZIP containing exactly one `.fdb`,
  or a folder (local or SMB UNC) whose latest ZIP or FDB backup is
  read automatically.
  Do not use a database file that is still running.
- Output: one UTF-8 BOM CSV row per ProcessID 3 profile.
- Dependencies are pinned and vendored in the source release; an offline
  build needs no network.

## Windows exe variants (0.24.2): x64/x86, dynamic CRT, CRT-static, Win7 legacy

Version 0.24.2 ships the same program in six MSVC build variants. The
source code, features, CSV columns, and calculations are identical; only
the CPU architecture, the C runtime (CRT) linkage, and the file size
differ:

| File | Architecture | CRT | Needs Visual C++ runtime? |
| --- | --- | --- | --- |
| `pos-fdb-stats-0.24.2-msvc.exe` | x64 (64-bit Windows) | dynamic | yes (`VCRUNTIME140.dll`) |
| `pos-fdb-stats-0.24.2-msvc-crt-static.exe` | x64 (64-bit Windows) | static, built in | no |
| `pos-fdb-stats-0.24.2-msvc-x86.exe` | x86 (32-bit Windows) | dynamic | yes (`VCRUNTIME140.dll`) |
| `pos-fdb-stats-0.24.2-msvc-crt-static-x86.exe` | x86 (32-bit Windows) | static, built in | no |
| `pos-fdb-stats-0.24.2-msvc-crt-static-win7-x86.exe` | x86, Windows 7 legacy | static, built in | no |
| `pos-fdb-stats-0.24.2-msvc-crt-static-win7.exe` | x64, Windows 7 legacy | static, built in | no |

How to choose:

- Most PCs (64-bit Windows): use
  `pos-fdb-stats-0.24.2-msvc-crt-static.exe` — a true single file with no
  `VCRUNTIME140.dll` dependency, so it runs when copied to other PCs
  whose installed runtimes are unknown.
- 32-bit Windows 10/11: use `pos-fdb-stats-0.24.2-msvc-crt-static-x86.exe`.
- Windows 7: use the `win7` legacy build for your architecture
  (`-win7-x86` for 32-bit, `-win7` for 64-bit). The four regular builds
  cannot start on Windows 7 (see Compatibility below).
  The x86 builds also run on 64-bit Windows, but the x64 build is
  preferred there.
- The dynamic CRT builds are smaller, but the PC must already have the
  Microsoft Visual C++ runtime installed; if it is missing, the program
  will not start.

All variants can coexist on the same PC. Pick one; there is no need to
install anything for any of them.

Compatibility: Windows 10/11 are verified for the four regular builds
(CI runner execution plus real-device acceptance of earlier versions).
Those builds cannot start on Windows 7: the modern Rust standard
library statically imports Windows 8/10 APIs (WaitOnAddress,
GetSystemTimePreciseAsFileTime, ProcessPrng). The two `win7` legacy
builds are compiled for the Rust `*-win7-windows-msvc` targets and
their import tables were verified to contain none of those APIs;
real Windows 7 confirmation is pending. Windows XP is not supported.

## Quick start (spare Windows 11 with Rust/Cargo and MSVC Build Tools)

1. Verify the download package with SHA-256 and extract it to a new folder.
2. Put the backup ZIP or `.fdb` in a local folder, for example
   `D:\Backup\Input`. A ZIP can be used directly, without extracting it first.
3. In an MSVC x64 Developer PowerShell, run the commands in
   `Windows-Commands.txt` from the extracted folder.
4. Acceptance check with a blank FDB first: the CSV should contain headers
   only. The full backup for this version is expected to have 3006 rows.
5. Close the program when done. There is nothing installed and no service
   to roll back. Keep the original backup and manage the new CSV separately.

## What the CSV keeps

Original scan time, ProcessID, ProcessDataID, RefValue, 2Sigma, Min, Max,
Scaling, Count, XAverage, the original `ProfileData_Raw` difference string,
and the decoded P1–P360 points. The seven calculated columns never overwrite
the vendor values.

Source timestamps are treated as UTC+0. The CSV keeps `DateRaw_UTC+0` and
adds a converted column such as `DateTime_UTC+8`, `DateTime_UTC-5`, or
`DateTime_UTC+0`, plus `UTCOffsetHours_Applied`. The default offset is +8
and can be set to an integer hour from -14 to +14
(`--utc-offset-hours`). If Excel / Power Query references an old time
column name, use the new name. The HTML interval, selected scan, and hints
all show the same UTC+X.

Min / Max are the extremes of the 360 points; Range = Max − Min;
ProfileMean is the profile centre, not an independently measured average
film thickness. Sigma_Pop uses the N denominator;
TwoSigma_Abs = 2 × Sigma_Pop; the percentage is
100 × TwoSigma_Abs / profile centre (blank when the centre is ≤ 0).
Source values and the original Firebird time are kept as-is; thickness
units are not converted.

## Format limits

Only the verified layout is supported: Firebird ODS 11.1, 8192-byte pages,
the POS2000 table layout, ProcessID 3, 360-point `A,100` profiles, and
matching single-segment primary records only. It does not rebuild SQL
transaction visibility, and does not support general Firebird, fragmented
records, other layouts, or backups that are still changing.

The export is the set of candidate profiles found in the file, not a
proof that the whole database was restored. Only 1116 of the rows were
checked against an existing CPD; the rest have not been verified row by
row. If the POS2000 version or FDB layout changes, re-verify with a
separate sample first.

## Time interval and thickness chart (same program)

- `--from` is inclusive; `--until` is exclusive. Both are read in the
  selected UTC+X, not the Windows time zone.
- `YYYY-MM-DD` means 00:00:00 on that day. `YYYY-MM-DDTHH:MM:SS.ffff`
  is also accepted; do not add a time-zone suffix.
- Example: to export 11/26 and 11/27, use
  `--from 2026-11-26 --until 2026-11-28`.
- Omitting the interval exports everything. Either end may be set alone.
- `--chart <new-file.html>` is optional and uses the same rows as the CSV.
- Open the HTML in Edge; no connection is needed. In the heatmap, one row
  is one scan and row spacing does not mean equal time spacing; click a
  row, or use the selector below, to see a single complete profile.
- Relative-centre mode shows each row's deviation from its own centre. It
  does not indicate a specification and does not average different
  products. The chart holds at most 5,000 rows; narrow the interval if
  there are more.

## ZIP limits

Only one non-encrypted, intact `.fdb` is read; Stored and Deflate are
supported. CPD files, nested ZIPs (compressed twice), multiple `.fdb`
files, and damaged files are rejected; a nested ZIP produces a clear
error telling you to unzip one level or select the original `.fdb` / a
ZIP containing exactly one `.fdb`. The ZIP and the extracted `.fdb` are each limited to
2 GiB. The program streams an FDB copy into the local temp directory,
verifies the ZIP CRC, and cleans the copy up when done. Leave at least
the extracted FDB size free on the temp disk; the full backup for this
version needs about 424 MB, plus space for the CSV / HTML output.
If the data is already a `.fdb`, pass it directly; no extraction copy
is made.

## GUI version

Double-click the Windows x64 GUI `.exe`; no PowerShell is needed.

Default folder and latest backup (0.21, extended in 0.22): put
`pos-fdb-stats.config.txt` next to the exe with, for example,
`DefaultFolder=\\NAS\Share\POS2000` (a local folder also works; UNC paths
are stored verbatim). On startup the GUI scans that folder, preselects the
latest backup — both `.zip` (compressed once, containing one `.fdb`) and
raw `.fdb` files are considered, and the newest overall wins
(watcher-style `-YYYYMMDD-HHMMSS` names sort by the embedded timestamp for
either extension; other names fall back to modification time; `.tmp-*`
partials are ignored) — and shows its filename and type (raw FDB or ZIP)
in the status line. The backup picker also
opens in that folder. Picking a backup manually updates `DefaultFolder` to
that file's folder, so the next launch remembers it. If the folder is
missing, unreadable, offline, or has no ZIP/FDB, the input stays blank and a
status note asks you to choose manually; the program does not crash. Note:
scanning an offline SMB folder at startup can delay the window opening by
the Windows network timeout. The backup is only read; CSV and chart output
must still be local paths. No SMB password is stored — Windows must already
be signed in to the share.

Choose
the language (Traditional Chinese / English / Deutsch) from "Language".
The system buttons in the native Windows open / save dialogs follow the
Windows display language. The program UI, the default language of a new
HTML export, and the default CSV and chart filenames follow the selected
language. A new HTML file can switch language by itself. Custom filenames
and already exported files are not renamed; switching language does not
change the source data, CSV column names, or numbers.

Example, for a backup named `Backup.zip`: Traditional Chinese
`Backup_厚度統計.csv` / `Backup_厚度分布.html`, English
`Backup_Thickness_Statistics.csv` / `Backup_Thickness_Profile.html`,
German `Backup_Dickenstatistik.csv` / `Backup_Dickenprofil.html`.

This package is source code only. It contains no production database or
customer production data. The Windows build is complete; the native
window, a blank-FDB check, and a known-backup row-count comparison were
verified on real Windows 11 hardware on 2026-12-11 (all passed).

## What changed in 0.19 (CSV columns and calculations unchanged)

- Skipped-record reasons are now broken down: the first stdout line
  `ID3_exported=...` keeps its original format, and stderr additionally
  prints `omitted_detail=non_primary/header_out_of_range/header_process_other/profile_format`,
  plus the layout fingerprint
  `ODS-11.1/8192/HREL-133/PREL-134/A,100/360`.
- 0.18 undercounted one case: headers with a ProcessID other than 3 or 5
  were silently skipped and not counted in `omitted`; 0.19 counts them
  as `header_process_other`.
- Duplicate keys now report a location: the error includes the
  ProcessDataID / profile parent and its data page and record number,
  instead of a single generic message.
- `unwrap()` calls on pointer pages, data pages, and record offsets are
  now `InvalidData` errors carrying the page number, instead of panics.
- Tests no longer depend on a real backup: a synthetic FDB fixture
  (a minimal valid ODS 11.1 file with 1 scan) now exercises the
  `read_db` / export path without production data. The real-backup test
  is still gated on environment variables.
- Unchanged: the layout is still pinned to the layout above, transaction
  visibility is still not rebuilt, only ProcessID 3 is exported, and
  units are still unconfirmed. Re-verify with a separate sample before
  changing the POS2000 version.

## What changed in 0.20 (CSV columns and calculations unchanged)

- MSVC build via GitHub Actions (`windows-latest`, target
  `x86_64-pc-windows-msvc`): the Windows exe is now built with the MSVC
  toolchain instead of a MinGW cross-compile.
- No code or logic change from 0.19. CSV columns and calculations are
  unchanged.

## What changed in 0.21 (CSV columns and calculations unchanged)

- Default folder: `pos-fdb-stats.config.txt` next to the exe holds
  `DefaultFolder=<path>` (local or SMB UNC, stored verbatim). The GUI
  preselects the latest ZIP in that folder at startup, the backup picker
  opens there, and picking a backup manually remembers its folder.
- CLI: a folder input (local or SMB UNC) resolves to the latest ZIP in
  that folder and prints `Latest ZIP selected: ...`. Latest means the
  newest embedded `-YYYYMMDD-HHMMSS` timestamp, falling back to
  modification time for other ZIP names; `.tmp-*` partials are ignored.
- Backup input may now be read from an SMB UNC path (read-only; a ZIP is
  still extracted to a local temp copy). CSV/chart output remains
  local-only and still refuses to overwrite.
- Parser, CSV columns, and calculations are unchanged.

## What changed in 0.22 (CSV columns and calculations unchanged)

- Latest-backup selection now considers both raw `.fdb` files and
  once-compressed `.zip` files (containing exactly one `.fdb`): GUI
  startup preselection from `DefaultFolder` and CLI folder input pick the
  newest overall, by embedded `-YYYYMMDD-HHMMSS` timestamp for either
  extension, otherwise by modification time. `.tmp-*` partials, other
  extensions, and directories are ignored. CLI folder input prints
  `Latest backup selected: ... (raw FDB)` or `(ZIP containing one FDB)`;
  the GUI status line shows the preselected filename and type.
- Direct reading of a raw `.fdb` and of a once-compressed ZIP works via
  GUI preselect, GUI manual pick, CLI file input, and CLI folder input.
- A nested ZIP (compressed twice) is not read recursively; it now fails
  with a clear message to unzip one level or select the original `.fdb`
  / a ZIP containing exactly one `.fdb`.
- `DefaultFolder` config format is unchanged; 0.21 config files keep
  working. Parser, CSV columns, and calculations are unchanged.

## What changed in 0.24.2 (CSV columns and calculations unchanged)

- The chart HTML is now Internet Explorer 11 compatible: JavaScript
  rewritten to ES5 and CSS to IE11-safe layout, so the thickness
  chart renders on the Windows 7 machine's default browser instead
  of showing a blank page. All chart features and languages kept.
- No functional change from 0.24.1.

## What changed in 0.24.1 (CSV columns and calculations unchanged)

- Added Windows 7 legacy CRT-static builds (x86 and x64) using the
  Rust `i686-win7-windows-msvc` / `x86_64-win7-windows-msvc` targets
  (nightly, `-Z build-std`). Same source and features; import tables
  verified free of Windows 8/10-only APIs. The four regular builds are
  unchanged in behaviour and still require Windows 10/11.
- No functional change from 0.24.

## What changed in 0.24 (CSV columns and calculations unchanged)

- Added 32-bit x86 builds (`i686-pc-windows-msvc`) alongside the x64
  builds, in both dynamic CRT and CRT-static forms: four exe variants
  total. See "Windows exe variants" above for how to choose.
- All variants declare PE subsystem version 6.01, but Windows 7/XP are
  not supported: Rust std statically imports Windows 8/10 APIs
  (WaitOnAddress, GetSystemTimePreciseAsFileTime, ProcessPrng).
- No functional change from 0.23: default-folder latest `.zip`/`.fdb`
  preselection, raw FDB and once-compressed ZIP reading, and the
  nested-ZIP clear error all behave the same in every variant. Parser,
  CSV columns, and calculations are unchanged.

## What changed in 0.23 (CSV columns and calculations unchanged)

- Two Windows build variants from the same source: the existing dynamic
  CRT exe (`pos-fdb-stats-0.23-msvc.exe`, needs the Visual C++ runtime)
  and a new CRT-static exe (`pos-fdb-stats-0.23-msvc-crt-static.exe`,
  runtime built in, no `VCRUNTIME140.dll` dependency, larger file).
  See "Windows exe variants" above for how to choose.
- No functional change from 0.22: default-folder latest `.zip`/`.fdb`
  preselection, raw FDB and once-compressed ZIP reading, and the
  nested-ZIP clear error all behave the same in both variants. Parser,
  CSV columns, and calculations are unchanged.

De-identification (GitHub edition, 2026-12-11): the internal database
filename was replaced with the generic example `Backup`, example paths
were changed to `D:\Backup`, and a specific system name was removed
from the GUI text. Table names are byte signatures required for parsing
and cannot be removed. CSV columns and calculations are unchanged.

## License

Dual-licensed under MIT or Apache-2.0, at your option. See
`LICENSE-MIT` and `LICENSE-APACHE`.
