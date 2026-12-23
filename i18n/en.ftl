## Application

app-tagline = Manage your device's nodes
about = Inspect and clean the nodes a Meshtastic or MeshCore device keeps.

## Command-line help

help-usage = Usage:
heading-commands = Commands
heading-connection = Connection
heading-selection = Selection
heading-output = Output
heading-action = Action
heading-arguments = Arguments
cmd-list = Show the device's nodes (default command)
cmd-clean = Remove nodes by type, stale or partially known
cmd-remove = Remove specific nodes
cmd-add = Add nodes from the links that share them
cmd-favorite = Mark nodes as favorites
cmd-unfavorite = Remove nodes from favorites
cmd-ignore = Ignore nodes (Meshtastic only)
cmd-unignore = Stop ignoring nodes (Meshtastic only)
cmd-set-time = Set the device clock to the system time
help-serial = Connect via serial. DEVICE (e.g. /dev/ttyUSB0) is auto-detected when omitted. Never falls back to TCP
help-tcp = Connect via TCP. HOST may be host, host:port or http://host:port; defaults to localhost. Without a port, 4403 (Meshtastic) and 5000 (MeshCore) are tried. Never falls back to serial
help-mesh = Network of the device. Auto-detected when omitted
help-type = Select nodes of these types, separated by commas: those of MeshCore (companion, repeater, room, sensor) or the roles of Meshtastic (client, router, tracker…)
help-unknown = Select partially-known nodes (no complete NodeInfo), in Meshtastic only. There it is the default when no other selection is given
help-older-than = Select nodes not heard for longer than DURATION (e.g. 30m, 24h, 7d, 2w). When several selections are given, all must match
help-include-never = With --older-than, also select nodes with no last-heard time
help-nodes = Nodes. In Meshtastic, their id: !aabbccdd, 0xaabbccdd or a decimal number. In MeshCore, the start of their public key: aabbccddeeff
help-links = Links that share a node, in quotes: https://meshtastic.org/v/#… for Meshtastic, or meshcore://… for MeshCore
help-sort-by = Column to sort the table by
help-reverse = Reverse the sort order (date: oldest first; text: Z→A)
help-verbose = Increase verbosity (-v connection details, -vv debug output)
help-dry-run = Show what would be removed without changing anything
help-yes = Remove without asking for confirmation
help-help = Print help
help-version = Print version
help-examples =
    Examples:
      mesh-node-manager                              Show the nodes, auto-detecting the device
      mesh-node-manager -t 192.168.1.10              Show the nodes of a device reachable via TCP
      mesh-node-manager list -T repeater,room        Show only repeaters and rooms
      mesh-node-manager clean -n                     Show which partially-known nodes would be removed
      mesh-node-manager clean -o 30d                 Remove nodes not heard for 30 days
      mesh-node-manager clean -T companion -o 7d     Remove companions not heard for 7 days
      mesh-node-manager remove '!aabbccdd'           Remove one specific node
      mesh-node-manager add 'meshcore://…'           Add a node from the link that shares it
      mesh-node-manager unfavorite '!aabbccdd'       Unmark a favorite so that it can be removed

    Favorites and ignored nodes are never removed.
    Use "mesh-node-manager <COMMAND> --help" for the options of each command.

## Argument errors

error-duration = invalid duration '{ $value }'; use e.g. 30m, 24h, 7d or 2w
error-host = invalid host '{ $value }'; use e.g. 192.168.1.10 or 192.168.1.10:4403
error-mesh = invalid network '{ $value }'; use meshtastic or meshcore
error-env-both = { $serial } and { $tcp } cannot be used together; unset one, or give --serial or --tcp
error-node-id = invalid node '{ $value }'; use e.g. !aabbccdd (Meshtastic) or aabbccddeeff (MeshCore)
error-link = it is not a link that shares a node: https://meshtastic.org/v/#… or meshcore://contact/add?…. Put it in quotes, as the shell gives & and # a meaning of its own
error-link-channel = it is a link to channels, not to a node
error-not-in-mesh = "{ $what }" does not exist in { $mesh }
error-no-criterion = say which nodes to clean, with --type or --older-than

## Connection

connecting-serial = Connecting via serial to { $device }…
connecting-tcp = Connecting via TCP to { $address }…
serial-multiple = Multiple serial ports found ({ $ports }); using { $port }. Use --serial DEVICE to choose another.
serial-none-fallback = No serial device detected. Trying TCP on localhost…
error = Error:
error-connect = could not connect to the device
error-no-serial = no serial device found; connect one or use --tcp
error-tcp-timeout = timed out waiting for the connection
error-not-recognised = it does not answer as a Meshtastic device nor as a MeshCore one. In MeshCore, only the companion firmware will do, in its version for this connection (USB or WiFi)
error-no-answer = the device did not answer
error-nodes-timeout = timed out waiting for the device's nodes
error-connection-closed = the device closed the connection
error-no-own-node = the device did not report its own node number
error-rejected = the device rejected the request ({ $reason })
error-link-mesh = the link of { $id } is of a { $mesh } node, but the device is a { $device } one; nothing was added
error-key-verified = its key is marked as verified on the device, and the link has a different one
error-set-time = Could not set the device time:
error-clock-ahead = its clock is { $delta } ahead, and the firmware does not let it be set back
time-set = Device clock set to the system time.
time-set-unconfirmed = Device time sent, but the device did not acknowledge it.

## Node table

summary-one = The { $mesh } device keeps { $count } node.
summary-other = The { $mesh } device keeps { $count } nodes.
summary-capacity-one = The { $mesh } device keeps { $count } node, out of { $capacity } possible.
summary-capacity-other = The { $mesh } device keeps { $count } nodes, out of { $capacity } possible.
no-nodes = The device keeps no other nodes.
no-nodes-of-type = There are no nodes of that type.
of-type-one = { $count } node of the requested type
of-type-other = { $count } nodes of the requested type
to-delete-zero = No nodes to remove
to-delete-one = { $count } node to remove
to-delete-other = { $count } nodes to remove
criteria-unknown = partially known
criteria-type = of type { $types }
criteria-older = not heard for more than { $age }
criteria-older-or-never = not heard for more than { $age } or never heard
criteria-explicit = requested nodes
col-id = Node ID
col-key = Key
col-name = Name
col-long-name = Long name
col-short-name = Short
col-type = Type
col-route = Route
col-hardware = Hardware
col-last-heard = Last heard
col-ago = Ago
route-direct = direct
route-hops-one = { $count } hop
route-hops-other = { $count } hops
never-heard = never
legend-own = own node
legend-delete = to remove
legend-favorite = favorite
legend-ignored = ignored
legend-unknown = partially known

## Notes

skip-not-found = { $id } is not among the device's nodes.
skip-ambiguous =
    { $id } may be any of these nodes; give more digits:
    { $ids }
skip-own = { $id } is the device's own node; skipped.
skip-favorite = { $id } is a favorite and will not be removed; unmark it first with the unfavorite command.
skip-ignored = { $id } is ignored and will not be removed, as that would drop the ignore flag; use the unignore command first.
note-clock-behind = The device clock is { $delta } behind, and nodes may seem to have been last heard longer ago than they were. The set-time command puts it right.
note-clock-ahead = The device clock is { $delta } ahead, and nodes may seem to have been last heard more recently than they were.
note-protected-one = { $count } matching node is kept because it is a favorite or ignored.
note-protected-other = { $count } matching nodes are kept because they are favorites or ignored.
note-never-heard-one = { $count } node has no last-heard time and was kept. The device probably had no valid clock when it heard it. Use --include-never to select it too, and the set-time command to give the device the current time.
note-never-heard-other = { $count } nodes have no last-heard time and were kept. The device probably had no valid clock when it heard them. Use --include-never to select them too, and the set-time command to give the device the current time.

## Removal

all-clean = All clean!
nothing-to-delete = Nothing to remove.
dry-run = Dry run:
dry-run-summary-one = { $count } node would be removed. Nothing was changed.
dry-run-summary-other = { $count } nodes would be removed. Nothing was changed.
confirm-one = Remove { $count } node?
confirm-other = Remove { $count } nodes?
confirm-hint = [y/N]
# Comma-separated answers accepted as "yes" (lowercase).
confirm-yes-answers = y, yes
cancelled = Cancelled. No nodes were removed.
removed = Removed { $id } ({ $name })
removed-unconfirmed = Removal of { $id } ({ $name }) sent, but not acknowledged
remove-failed = Could not remove { $id }: { $error }
result-one = { $removed } of { $count } node removed.
result-other = { $removed } of { $count } nodes removed.

## Adding

added = Added { $id } ({ $name })
add-updated = Updated { $id } ({ $name }), which the device already knew, with the data in the link
add-already = { $id } ({ $name }) is already among the device's nodes.
add-unconfirmed = { $id } ({ $name }) sent, but not acknowledged
add-failed = Could not add { $id } ({ $name }): { $error }
note-added-ignored = The link asks to ignore { $id }: use the unignore command to undo it.
note-added-favorite = Meshtastic marks the nodes added this way as favorites, so that they are not dropped when it runs out of room. Use the unfavorite command to unmark them.

## Node flags

flag-unconfirmed = Change for { $id } ({ $name }) sent, but not acknowledged
flag-failed = Could not change { $id }: { $error }
favorite-already = { $id } is already a favorite.
favorite-not = { $id } is not a favorite.
favorite-added = Added { $id } ({ $name }) to favorites
favorite-removed = Removed { $id } ({ $name }) from favorites
ignore-already = { $id } is already ignored.
ignore-not = { $id } is not ignored.
ignore-added = Now ignoring { $id } ({ $name })
ignore-removed = No longer ignoring { $id } ({ $name })
