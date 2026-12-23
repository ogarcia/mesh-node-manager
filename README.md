<div align="center">

<img src="assets/mesh-node-manager-icon.svg" alt="Mesh Node Manager" width="128" height="128">

# Mesh Node Manager

**Keep the node list of your [Meshtastic](https://meshtastic.org) or [MeshCore](https://meshcore.io) radio in order**

*See every node your radio keeps, and clear out those it no longer needs.*

[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-34435e?style=for-the-badge)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-single%20binary-e66100?style=for-the-badge&logo=rust&logoColor=white)](#installation)
[![Radio over serial · TCP](https://img.shields.io/badge/radio-serial%20%C2%B7%20TCP-34435e?style=for-the-badge)](#connection)
<br>
[![Meshtastic client API](https://img.shields.io/badge/Meshtastic-client%20API-67ea94?style=for-the-badge)](https://meshtastic.org/docs/development/device/client-api/)
[![MeshCore companion protocol](https://img.shields.io/badge/MeshCore-companion%20protocol-e15a50?style=for-the-badge)](https://meshcore.io)
[![English · Español](https://img.shields.io/badge/speaks-English%20%C2%B7%20Espa%C3%B1ol-4a5568?style=for-the-badge)](#translations)

[Installation](#installation) · [Usage](#usage) · [Environment](#environment-variables) · [Cleaning](#cleaning) · [The two networks](#the-two-networks) · [Development](#development)

</div>

---

Radios accumulate nodes over time: devices heard once months ago, nodes that
were never fully identified, or entries left behind by moved hardware. This
tool connects to your radio, finds out which network it speaks, shows its
nodes in a table, and removes those you choose after asking for confirmation.

```
$ mesh-node-manager clean --type repeater --older-than 1d --dry-run
The MeshCore device keeps 14 nodes, out of 350 possible.

2 nodes to remove — of type repeater + not heard for more than 1d
╭────┬───┬──────────────┬─────────────────────────┬───────────┬────────┬──────────────────┬─────────────╮
│  # │   │ Key          │ Name                    │ Type      │ Route  │ Last heard       │ Ago         │
├────┼───┼──────────────┼─────────────────────────┼───────────┼────────┼──────────────────┼─────────────┤
│  0 │ ★ │ c0debabec0de │ Honest Mistake          │ companion │ —      │ —                │ —           │
│  1 │ ♥ │ 4de8f5eeb0a2 │ Rainy Monforte Repeater │ repeater  │ direct │ 2026-12-22 19:41 │ 2h 6m       │
│  2 │ · │ e56ad295dfc2 │ Sunny Carme Room        │ room      │ 1 hop  │ 2026-12-22 20:26 │ 1h 21m      │
│  3 │ · │ 87020b5bef41 │ Xiana Cee               │ companion │ —      │ 2026-12-22 20:18 │ 1h 29m      │
│  4 │ · │ 56cc6a84435e │ Uxía A Coruña Repeater  │ repeater  │ 2 hops │ 2026-12-22 19:28 │ 2h 19m      │
│  5 │ · │ 7fdbc4f37fb1 │ Swift Pontevedra Sensor │ sensor    │ 1 hop  │ 2026-12-22 18:52 │ 2h 55m      │
│  6 │ · │ dec0d01958ea │ Santiago Cathedral      │ repeater  │ 2 hops │ 2026-12-22 18:14 │ 3h 34m      │
│  7 │ · │ 56bb5c10d5b6 │ Iria Mondoñedo          │ companion │ 1 hop  │ 2026-12-22 17:18 │ 4h 29m      │
│  8 │ · │ 9224ba8beff0 │ Rusty Muros             │ companion │ —      │ 2026-12-22 14:47 │ 7h          │
│  9 │ · │ ebc1375f199d │ Quiet Anxo Sensor       │ sensor    │ direct │ 2026-12-22 10:09 │ 11h 38m     │
│ 10 │ · │ 7c6c89df01a7 │ Farum Finisterrae       │ repeater  │ 3 hops │ 2026-12-22 00:50 │ 20h 57m     │
│ 11 │ · │ d4ae4f84bcbd │ Fiz Carballo            │ companion │ 1 hop  │ 2026-12-20 02:00 │ 2d 19h 48m  │
│ 12 │ · │ b2aea8440b1a │ Problem Child           │ companion │ 2 hops │ 2026-12-08 18:38 │ 14d 3h 9m   │
│ 13 │ ✗ │ 749e36c30f54 │ Hércules Tower          │ repeater  │ 1 hop  │ 2026-12-17 20:55 │ 5d 52m      │
│ 14 │ ✗ │ a5eb327ebe88 │ Stormy Xiana Repeater   │ repeater  │ direct │ 2026-11-25 06:19 │ 27d 15h 28m │
╰────┴───┴──────────────┴─────────────────────────┴───────────┴────────┴──────────────────┴─────────────╯
★ own node · ✗ to remove · ♥ favorite

╭─────────────────────────────────────────────────────────╮
│ Dry run: 2 nodes would be removed. Nothing was changed. │
╰─────────────────────────────────────────────────────────╯
```

## Features

- **Two networks, one tool**: Meshtastic and MeshCore, told apart by
  themselves.
- **Read-only by default**: without a command it just lists the nodes.
- **Cleanup** of nodes by type, of those not heard for a given time, or of
  those only partially known, with a dry-run mode.
- **Explicit removal** of specific nodes.
- **Adding nodes** from the links that the applications share.
- **Favorites and ignored nodes**: mark and unmark them. They are never
  removed, and neither is your own node.
- **Confirmed changes**: each request waits for the device to acknowledge it.
- **Few dependencies**: both protocols are spoken by its own code.

## Installation

There are static binaries for Linux, which need nothing installed, built from
the latest code:
[amd64](https://github.com/ogarcia/mesh-node-manager/releases/download/latest/mesh-node-manager-linux-amd64)
and
[aarch64](https://github.com/ogarcia/mesh-node-manager/releases/download/latest/mesh-node-manager-linux-aarch64).

```bash
curl -fLo mesh-node-manager https://github.com/ogarcia/mesh-node-manager/releases/download/latest/mesh-node-manager-linux-amd64
chmod +x mesh-node-manager
./mesh-node-manager --help
```

### From source

You need a recent stable Rust toolchain (edition 2024), and nothing else: the
Meshtastic protobufs are compiled without `protoc`.

```bash
cargo install --path .
```

Or build it and run it from the repository:

```bash
cargo build --release
./target/release/mesh-node-manager --help
```

## Usage

```
mesh-node-manager [OPTIONS] [COMMAND]
```

| Command | Description |
|---------|-------------|
| `list` | Show the nodes. **Default** when no command is given. |
| `clean` | Remove nodes by type, stale or partially known. |
| `remove NODE...` | Remove specific nodes. |
| `add LINK...` | Add nodes from the links that share them. |
| `favorite NODE...` / `unfavorite NODE...` | Mark or unmark nodes as favorites. |
| `ignore NODE...` / `unignore NODE...` | Ignore nodes or stop ignoring them. Meshtastic only. |
| `set-time` | Set the device clock to the system time. |

`NODE` is what the *Node ID* or *Key* column of the table shows:

- In **Meshtastic**, a node id: `!aabbccdd`, `0xaabbccdd` or a decimal number.
  Quote ids starting with `!`, as some shells use it for history expansion.
- In **MeshCore**, the start of a public key, with as many digits as it takes
  to tell it from the others: `aabbccddeeff`, or just `aabb`.

Run `mesh-node-manager <COMMAND> --help` for the options of each command.

### Connection

These options can go before or after the command.

| Option | Description |
|--------|-------------|
| `-s`, `--serial`, `--port [DEVICE]` | Connect via serial. `DEVICE` is auto-detected when omitted. Never falls back to TCP. |
| `-t`, `--tcp`, `--host [HOST]` | Connect via TCP. `HOST` may be `host`, `host:port` or `http://host:port`; defaults to `localhost`. Never falls back to serial. |
| *(neither)* | Auto mode: serial first, then TCP on localhost. |
| `-m`, `--mesh meshtastic\|meshcore` | Network of the device. Detected when omitted. |
| `-v`, `-vv` | Connection details / debug output. |

Without a port, the usual ones are tried over TCP: 4403 for Meshtastic and
5000 for MeshCore.

Serial auto-detection only considers USB ports and prefers the USB bridges
used on LoRa boards (CP210x, CH340/CH9102, FTDI, Espressif, nRF52, Seeed,
RP2040).

It also works through [Tastic Splitter](https://github.com/ogarcia/tasticsplitter)
and [Core Splitter](https://github.com/ogarcia/coresplitter), which let
several clients share a radio.

### Environment variables

To avoid giving the connection each time, set it in the environment:

| Variable | Same as | Example |
|----------|---------|---------|
| `MESH_NODE_MANAGER_SERIAL` | `--serial` | `/dev/ttyUSB0` |
| `MESH_NODE_MANAGER_TCP` | `--tcp` | `192.168.1.10:5050` |
| `MESH_NODE_MANAGER_MESH` | `--mesh` | `meshcore` |

```bash
export MESH_NODE_MANAGER_TCP=192.168.1.10:5050
mesh-node-manager list
```

Options always win: with `--serial` or `--tcp`, neither of the first two
variables counts. Without those options, only one of the two may be set. An
empty variable is the same as none. No variable can skip the confirmation
before removing nodes: that takes `--yes`.

These common ones are followed too:

| Variable | Effect |
|----------|--------|
| `LC_ALL`, `LC_MESSAGES`, `LANG` | Language of the messages: the first one set, in that order. |
| `TZ` | Time zone of the dates, instead of the system's. |
| `NO_COLOR` | No colors, if not empty. |
| `CLICOLOR_FORCE` | Colors even when the output is not a terminal, if not empty. `NO_COLOR` wins. |
| `TERM` | No colors if it is `dumb`. |

### Selecting by type

`-T`, `--type` takes one or more types, separated by commas, in both `list`
and `clean`. They are the ones the *Type* column shows:

| Network | Types |
|---------|-------|
| MeshCore | `companion` (or `chat`), `repeater`, `room`, `sensor`, `unknown` |
| Meshtastic | The role: `client`, `client-mute`, `client-hidden`, `client-base`, `router`, `router-late`, `router-client`, `repeater`, `tracker`, `sensor`, `tak`, `tak-tracker`, `lost-and-found`, `unknown` |

### Cleaning

| Option | Description |
|--------|-------------|
| `-T`, `--type TYPE,...` | Nodes of any of these types. |
| `-o`, `--older-than DURATION` | Nodes not heard for longer than `DURATION` (`30m`, `24h`, `7d`, `2w`, …). |
| `-u`, `--unknown` | Partially-known nodes: those whose NodeInfo was never received. Meshtastic only, where it is the **default** when no other criterion is given. |
| `--include-never` | With `--older-than`, also select nodes with no last-heard time. |
| `-n`, `--dry-run` | Show what would be removed without changing anything. |
| `-y`, `--yes` | Remove without asking for confirmation. |
| `--sort-by date\|name\|id\|type\|hardware` | Table sort column. Default: `date` (newest first). Also for `list`. |
| `--reverse` | Reverse the sort order. Also for `list`. |

Criteria can be combined: all of them must match. `remove` also accepts
`--dry-run` and `--yes`.

### Adding nodes

`add` takes one or more links, as the applications of each network share them,
often as a QR code:

| Network | Link |
|---------|------|
| Meshtastic | `https://meshtastic.org/v/#…` |
| MeshCore | `meshcore://contact/add?name=…&public_key=…&type=…` |
| MeshCore, a whole advert | `meshcore://` and hexadecimal digits |

```bash
mesh-node-manager add 'meshcore://contact/add?name=Ana&public_key=9cd8…65b1&type=1'
```

Always quote them: the shell gives `&`, `?` and `#` a meaning of its own.

- A node the device already has is left as it is. Meshtastic ones are updated
  if they were only partially known, or if the link has another key.
- **Meshtastic** marks the nodes added as favorites, for them not to be the
  first to go when it runs out of room (except on a device with the
  `client-base` role). To remove one, unmark it first.
- **MeshCore** shows as *last heard* the time a node was added, until it hears
  from it.
- Links to channels are not supported.

### Protected nodes

Your own node, favorites and ignored nodes are never removed, not even with
`remove`. The device keeps both marks with the node itself, so removing it
would also drop them. To remove one of these nodes, unmark it first:

```bash
mesh-node-manager unfavorite '!aabbccdd'
mesh-node-manager remove '!aabbccdd'
```

### Examples

```bash
mesh-node-manager                            # show the nodes
mesh-node-manager -t 192.168.1.10 list       # same, via TCP
mesh-node-manager list -T repeater,room      # only repeaters and rooms
mesh-node-manager clean -n                   # preview partially-known nodes
mesh-node-manager clean -o 30d               # nodes not heard for 30 days
mesh-node-manager clean -T companion -o 7d   # companions not heard for 7 days
mesh-node-manager clean -u -o 7d -y          # unknown and older than 7 days, no prompt
mesh-node-manager remove '!aabbccdd'         # one specific node
mesh-node-manager favorite aabbccddeeff      # mark a favorite
mesh-node-manager add 'meshcore://…'         # add a node from its link
```

### Reading the table

| Marker | Meaning |
|--------|---------|
| `★` | Your own node (row 0, never removed) |
| `♥` | Favorite (listed after your own node, protected) |
| `⊘` | Ignored (protected) |
| `✗` | Selected for removal (listed last) |
| `✦` | Next to the id: partially-known node |

## The two networks

| | Meshtastic | MeshCore |
|---|---|---|
| Firmware | Any role | Companion, in its USB or WiFi version |
| Nodes are known by | Their number | Their public key |
| Partially-known nodes | Yes | No: a contact is always complete |
| Ignored nodes | Yes | No |
| `clean` with no criterion | Partially-known nodes | An error: say which |
| `set-time` | Always | Only forward: the firmware does not let the clock be set back |

### Last-heard times

They depend on the clock of the device, and many boards have none that
survives a power cut: they only get the time from an application.

- **Meshtastic** keeps no time for what it hears before having one: the node
  shows *never* in the *Ago* column. It may well be recent, so
  `clean --older-than` keeps it unless `--include-never` is given.
- **MeshCore** goes on from the last time it knew, so nodes may seem to have
  been heard longer ago than they were. The tool warns when the clock is off:
  look at the table before cleaning by age.

In both, `set-time` gives the device the current time, and nodes heard from
then on get a proper one.

## Development

```bash
cargo test
cargo clippy --all-targets
cargo fmt
```

To try it without a radio, or without risking one, meshctl has [pretend
radios](https://meshctl.ogarcia.me/fakes.html) of both networks.

| Module | Purpose |
|--------|---------|
| `src/main.rs` | Orchestration: one function per command |
| `src/cli.rs` | Commands, arguments and their parsers |
| `src/device.rs` | Telling the networks apart, and what both can do |
| `src/meshtastic.rs` | Meshtastic session: nodedb and admin requests |
| `src/meshcore.rs` | MeshCore session: contacts and commands |
| `src/link.rs` | Serial ports and TCP |
| `src/nodes.rs` | Pure selection and sorting logic |
| `src/share.rs` | Links that share a node |
| `src/display.rs` | The table and the panels |
| `src/term.rs` | Colours, text width and diagnostics |
| `src/i18n.rs` | Messages in each language |

The Meshtastic protobufs are vendored under `protobufs/`;
`tools/update-protobufs.sh` replaces them with those of another revision.

### Translations

Messages live in `i18n/<language>.ftl`, in a small subset of
[Fluent](https://projectfluent.org/), and are embedded in the binary. The
language follows `LC_ALL`, `LC_MESSAGES` or `LANG`, with English as fallback.

To add a language, copy `i18n/en.ftl`, translate the values and add the file
to `LANGUAGES` in `src/i18n.rs`. The tests check that no message or
placeholder is missing.

---

<div align="center">

Sibling of [meshctl](https://github.com/ogarcia/meshctl),
[Tastic Splitter](https://github.com/ogarcia/tasticsplitter) and
[Core Splitter](https://github.com/ogarcia/coresplitter).

</div>
