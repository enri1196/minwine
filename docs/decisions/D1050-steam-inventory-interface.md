# D1050. M11: ISteamInventory V002 and V003 with every method forwarded, purchases and item writes too, and the bridge probe's check filter (amends D787, D1001, D1037, D1039)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1051
- **Superseded by:** —

The Steam bridge describes `STEAMINVENTORY_INTERFACE_V002` (37 slots) and `V003`
(38 slots). Every slot is named and every method goes to the user's Linux client,
as Steam on Windows does it: reads, item grants, exchanges, trades, property updates
and `StartPurchase`. Nothing is refused. Callbacks 4700 to 4705 reach the game in the
Windows layout. This is slice S12 of `docs/steam-bridge-plan.md`.

## Writes and purchases are forwarded

The user decided this on 2026-12-22. It replaces the plan's first answer to Q14,
which refused all of them. A game makes these calls on Windows, compatibility comes
first, and minwine is no sandbox (D89).

- **Methods this covers:** `StartPurchase`, `GenerateItems`, `GrantPromoItems`,
  `AddPromoItem`, `AddPromoItems`, `ConsumeItem`, `ExchangeItems`,
  `TransferItemQuantity`, `TriggerItemDrop`, `TradeItems`, `SendItemDropHeartbeat`,
  `StartUpdateProperties`, `SetProperty`, `RemoveProperty` and
  `SubmitUpdateProperties`.
- **What they can do.** They change the user's real inventory. Valve's reference
  says that a consumed item cannot be recovered, and that `StartPurchase` prompts
  the user in the Steam overlay to complete the purchase. minwine does not draw the
  overlay in a game's window (D817), so how that prompt appears under minwine is not
  known.
- **The refusals in other interfaces stay as they are here** (D1046, D1049).
- **`TradeItems` is `social`** (D1046): it reaches another player, so its first call
  gives one log line, without what was sent. The rest change the user's own inventory
  only.
- **The probe never makes one of these calls.** Host tests against a fake client
  cover them.

## The two versions

V002 is what NieR Replicant's `steam_api64.dll` asks for (D1001 gave it a slot count
only). The newer DLLs read here ask for V003.

| | V002 | V003 |
|---|---|---|
| 28 `GetItemsWithPrices` | ids, prices, length | ids, prices, second prices, length |
| 29 `GetItemPrice` | id, price | id, price, second price |
| 37 `InspectItem` | — | result, token |

In the Windows client the other methods are one function for both versions, and V002's
two price methods pass NULL for the second price. The length and the pointers sit at
other places in the two, so each version has its own line.

**`SetProperty` is four overloads**, in the opposite order on the two sides:

| | float | int64 | bool | string |
|---|---:|---:|---:|---:|
| Windows slot | 32 | 33 | 34 | 35 |
| Linux slot | 35 | 34 | 33 | 32 |

The float goes in a float register (D1042).

## Values

- A result handle is an `int32`, and −1 is the invalid one. 0 can be a good handle.
- An item id, an update handle and a price have 64 bits, an item definition and a
  count 32.
- `SteamItemDetails_t` is 16 bytes with the same members on both sides, so an array of
  them is the guest's own memory. So is every other array and result pointer.
- A NULL count pointer in `GetItemDefinitionIDs` or
  `GetEligiblePromoItemDefinitionIDs` crashes in both clients, which read it first.
  The bridge passes it on, as every pointer.

| id | callback | Windows | Linux |
|---:|---|---:|---:|
| 4700 | `SteamInventoryResultReady_t` | 8 | 8 |
| 4701 | `SteamInventoryFullUpdate_t` | 4 | 4 |
| 4702 | `SteamInventoryDefinitionUpdate_t` | 1 | 1 |
| 4703 | `SteamInventoryEligiblePromoItemDefIDs_t` | 20 | 20 |
| 4704 | `SteamInventoryStartPurchaseResult_t` | 24 | 20 |
| 4705 | `SteamInventoryRequestPricesResult_t` | 8 | 8 |

Only 4704 is converted: its two 64-bit numbers move from 4 to 8.

## Sources

- **Names and slots:** the flat exports of the shipped `steam_api64.dll` copies, and
  the vtables of both clients, which have as many slots.
- **Signatures and callback members:** Valve's reference for ISteamInventory, which
  describes V002.
- **Not on that page:** `TradeItems`, `InspectItem` and the second price. Their
  arguments come from what `lsteamclient` (Proton 11.0, read for behaviour only)
  loads and what the clients' code uses. That the second price is the one before a
  discount is inferred.
- **Callback ids and sizes:** both clients' code.

## The probe runs named checks

- `cargo xtask steam-check --bridge --only <name>...` makes only the checks named: a
  name, or the start of some and `*`. It asks for no interface version. Without
  `--only` nothing changes.
- A check may have two good answers, with `|` between them, where the account or the
  app decides how much there is to read. The line shows which one it was.

## Checks

- **Host tests:** every slot of both versions with junk in the upper bits, a false and
  a true answer, NULL pointers, the four overloads at their Linux slots, the one log
  line of `TradeItems`, a slot past the last, and each callback.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22), reads only:
  - `inventory.all-items: none-owned`. The handle, 4700, the status, the count, the
    time and `CheckResultSteamID` are right in both versions, and nothing is written
    behind an `int32`. The account has no Spacewar item.
  - `inventory.definitions: none-loaded`. `LoadItemDefinitions` answers true and no
    definition arrives.
  - `inventory.prices: access-denied`. 4705 arrives with result 15.
  - A Linux program that makes the same calls on the client itself, without minwine,
    got the same three answers.
- **Not exercised live:** the layout of an item, a definition or a price list, as there
  was none to read; every write and `StartPurchase`; `InspectItem`; the serialized
  results; the promo calls; 4702, 4703 and 4704.
- **No game run.** No log here shows a game that calls the interface.

**Amends.** D787's interface set. D1001 on V002's anonymous slots. D1037, which kept
purchases and inventory grants for a question to the user: this is the answer. D1039's
probe, which ran every check each time and had one good answer for each.

**Rules out.** Refusing an ISteamInventory method. A write to an inventory, or a
purchase, by the probe.
