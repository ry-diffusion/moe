# A plugin manifest may declare an icon, and a card's external id is drawn as a chip with it

Status: accepted
Date: 2026-12-19
Card: #732

## Context

A card mirrored by a plugin stores `external_id` as `<plugin>:<id>` ("backboard:665"). The UI drew it raw, in monospace, beside a generic bookmark. The user asked for the owner's icon and the number. Plugins had no way to say what their icon is; the Settings page hard-codes one per built-in plugin.

## Decision

1. `moe_plugins::Manifest` gains `icon: Option<String>`, read from the manifest's optional `"icon"`: a name of Moe's bundled icon set, the same vocabulary as a view's `icon`. It is additive: a manifest without it is valid, and the plugin API version does not change. The built-in backboard plugin declares `columns`. 2. `moe_ui::link_chip` draws an external id as a chip: the icon and the id alone, never the `<plugin>:` prefix. The stored value is unchanged. 3. The icon is looked for in this order: the manifest's icon; the icon of the project whose name is the plugin's; a neutral link icon. 4. A click sends the plugin the action `open` when the plugin is enabled, loaded without error and holds an `open:` permission; otherwise it copies the id. 5. The chip is used wherever an external id is shown: the card popover (not pressable, it is a tooltip) and the board's card.

## Options considered

An icon file shipped by the plugin (svg/png in its folder): rejected for now, an untrusted plugin would put an arbitrary image in the chrome and the web bundle would have to serve it; a name from the bundled set is safe and already what views use. A new WIT call to open one item by id: deferred, it is a plugin API change (MINOR bump); the existing `open` action is what the backboard plugin already answers. Keeping the raw id beside the icon: rejected by the user.

## Consequences

Easier: any plugin marks what it owns with one manifest line. Harder: `open` opens the owner's app, not the exact item; opening the item itself needs the deferred API. `PluginInfo` and `PluginCard` (moe-ui) carry the icon too. The Settings page still has its own table of icons for built-ins; it can read the manifest's later.
