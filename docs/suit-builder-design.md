# Suit Builder design

Status: designed, 2026-11-20 (branch `suit-builder-design`, from main `e4ee8eda`); nothing built.
ACE citations are under `reference/ext/ACE/Source/ACE.Server/` unless they name `ACE.Entity`;
world-database counts are from the local ACE world (base v0.8.8, patch v0.9.296), and spell facts
from the portal DAT's spell table (`0x0E00000E`, 6266 spells, 139 equipment sets).

**Summary.** The Suit Builder takes a character to dress (the wearer), a list of spell families
each at a wanted tier ("Legendary Strength", "Epic Invulnerability"), the slots the player allows,
and rating goals (damage, crit damage, damage resist, ...), and picks from every character's
holdings on the world, mules included, the set of armour, underclothes, jewellery, cloak, trinket
and aetheria that brings the most wanted families at their tier, then meets the rating goals, then
has the most armour. Multi-slot armour enters as every shape the three reduction tools can cut it
to, and a suit says which tool to use on which piece. Under ACE's rules a family is a spell
*category*, and only the strongest spell of a category on the wearer counts. Two items can be worn
together only when their coverage masks do not overlap. Ratings add up with no cap. The problem is
set cover (wanted families are the elements, items are the sets) inside a set-packing constraint
(each body slot is used at most once). It is NP-hard in general. At the game's size (about 21 slots,
a few dozen wanted families) a hand-written exact search solves it: Algorithm X-style branching on
the rarest family, bitsets, dominance pruning and a per-slot memo for filling the rest. It lives in
a new pure crate, `ac-suit`, with no server, tested on small hand-made suits. The window opens from
the Items window.

## 1. The request, and four corrections from the rules

The user's words: specify the spells the suit must have, the slots allowed and the item ratings
wanted; consider only underclothes (shirts, pants) as clothing, "no clothing that covers hands,
feet, head because those cannot be tinkered with steel"; consider multi-slot armour reduced "to
specific slots using tailoring ... all possible slots".

The rules confirm the shape of this, but four things work differently in ACE than the request
assumes. The design follows ACE and asks about each in §11:

1. **Steel on clothing is the other way round.** Armour tinkering (steel and the other armour
   salvages) is allowed on a Clothing item only if it covers exactly the head, hands or feet. A
   shirt or pants never qualifies. The target must also have an armour level and a workmanship
   (RecipeManager_New.cs:269-281), and loot-generated underclothes get no armour level at all
   (LootGenerationFactory_Clothing.cs:117, 170-178). So shirts and pants can never take steel, and
   cloth gloves, caps and shoes can. The user's rule (underclothes yes, extremity clothing no) is
   still a sensible default: extremity slots are better filled by armour. It is an option, and the
   reason given in the request is not ACE's.
2. **Reduction is not "any slot it covers".** Each tool has a fixed rule (§2.5). Anything that
   covers the chest can only become chest armour, so a coat never becomes sleeves. Going the other
   way, a single-slot piece can *move*: pauldrons become bracers and tassets become greaves.
3. **A "spell" is a family, and the family is the spell category.** Minor, Major, Epic and
   Legendary Strength share category 261 at powers 5, 15, 25 and 35. Blood Thirst and Spirit
   Thirst share category 323. Only the highest power in a category takes effect, so names mislead
   and powers decide (§2.6).
4. **Only spells cast on the wearer can be covered by a suit.** Item-school spells such as
   Impenetrability or the banes are cast on the item that carries them, not on the wearer
   (Creature_Magic.cs:113-130). They belong to that piece and are not a suit-wide cover.

## 2. The game's rules

### 2.1 Slots

Clothing and armour are worn by coverage (`ClothingPriority`, the CoverageMask). Everything else
is worn by location (`CurrentWieldedLocation`, an EquipMask bit). The builder's slots are the
union of the two:

| slot | how worn | bit | ACE |
|---|---|---|---|
| head | coverage `Head` | 0x4000 | ACE.Entity/Enum/CoverageMask.cs:26 |
| chest, abdomen, upper arms, lower arms (outer) | coverage `Outerwear*` | 0x400, 0x800, 0x1000, 0x2000 | CoverageMask.cs:22-25 |
| upper legs, lower legs (outer) | coverage `Outerwear*` | 0x100, 0x200 | CoverageMask.cs:20-21 |
| hands, feet | coverage `Hands`, `Feet` | 0x8000, 0x10000 | CoverageMask.cs:27-28 |
| shirt: under chest, upper arms, lower arms | coverage `Underwear*` | 0x8, 0x20, 0x40 | CoverageMask.cs:16, 18-19 |
| shirt or pants: under abdomen | coverage `UnderwearAbdomen` | 0x10 | CoverageMask.cs:17 |
| pants: under upper legs, lower legs | coverage `Underwear*` | 0x2, 0x4 | CoverageMask.cs:14-15 |
| (unnamed) | coverage `Unknown`, set on some breeches (0x13) | 0x1 | CoverageMask.cs:13 |
| cloak | coverage 0x20000, outside the enum; ValidLocations `Cloak` | 0x20000 | world DB: 19 cloaks |
| neck, left and right wrist, left and right finger | location | 0x8000, 0x10000, 0x20000, 0x40000, 0x80000 | ACE.Entity/Enum/EquipMask.cs:27-31 |
| trinket | location `TrinketOne` | 0x4000000 | EquipMask.cs:38 |
| blue, yellow, red sigil (aetheria) | location, each needs its unlock flag | 0x10000000-0x40000000 | EquipMask.cs:40-42; Player_Inventory.cs:1771-1779 |
| main hand, off hand (option, §11) | location `MeleeWeapon`/`MissileWeapon`/`Held`/`TwoHanded`, `Shield` | 0x100000-0x2000000 | EquipMask.cs:32-37 |

A full suit is 9 armour slots, shirt and pants (6 under slots), 5 jewellery, trinket, cloak and 3
sigils: 21 player-facing slots and 27 bits. The bitmask is a `u64`: coverage bits as they are in
the low 32, and the location bits in the high 32.

### 2.2 What can be worn together

| rule | ACE |
|---|---|
| Clothing and armour conflict exactly when their `ClothingPriority` masks overlap | Creature_Equipment.cs:86-89, 102-103 |
| A clothing or armour piece is always put on at its whole `ValidLocations`, never on part of it | Player_Inventory.cs:1789-1791 |
| Anything else conflicts when its wield location overlaps an equipped item's | Creature_Equipment.cs:105 |
| A conflict is refused with "You must remove your X to wield Y" | Player_Inventory.cs:1801-1809 |
| The location asked for must be one of the item's `ValidLocations` | Player_Inventory.cs:1746-1756 |
| A sigil slot needs its aetheria colour unlocked | Player_Inventory.cs:1771-1779 |
| Nothing requires underclothes under armour. Under and outer bits are different bits, so a shirt and a breastplate never conflict | CoverageMask.cs:14-25 |
| The layering tools set only `TopLayerPriority`, which is drawing order, not what can be worn | Tailoring.cs:470-482 |

So the packing constraint is a plain bit test: the chosen pieces' masks must be pairwise
disjoint. A robe (all outer bits plus feet) excludes every armour piece. A shirt that covers the
under abdomen excludes pants that cover it too.

### 2.3 Shapes in the world database

Counts of armour (ItemType 2) and clothing (ItemType 4) weenies by `ValidLocations` and coverage:

| shape | ValidLocations | coverage | weenies |
|---|---|---|---|
| helm / hat | 0x1 | 0x4000 | 331 armour, 33 clothing |
| breastplate | 0x200 | 0x400 | 177 |
| gauntlets / gloves | 0x20 | 0x8000 | 152 armour, 3 clothing |
| girth | 0x400 | 0x800 | 130 |
| leggings (abdomen, upper and lower legs) | 0x6400 | 0xB00 | 116 |
| boots / shoes | 0x100 or 0x180 | 0x10000 | 133 armour, 14 clothing |
| sleeves | 0x1800 | 0x3000 | 93 |
| pauldrons, bracers | 0x800, 0x1000 | 0x1000, 0x2000 | 86, 86 |
| coat (chest, both arms) | 0x1A00 | 0x3400 | 86 |
| greaves, tassets | 0x4000, 0x2000 | 0x200, 0x100 | 75, 73 |
| leg pair (upper and lower legs) | 0x6000 | 0x300 | 72 |
| hauberk (chest, abdomen, both arms) | 0x1E00 | 0x3C00 | 41 |
| robe (all outer, feet) | 0x7F00 | 0x13F00 | 17 armour, 84 clothing |
| shirt | 0xE, 0x1E, 0x1A, 0x2 | 0x28, 0x68, 0x78 | 40, 25, 3, 1, ... |
| pants | 0xC4, 0x44 | 0x16, 0x13, 0x3 | 27, 6, 3 |
| raiment (shirt and pants in one) | 0xDE | 0x7E | 24 |
| cloak | 0x8000000 | 0x20000 | 19 |

### 2.4 Which clothing counts as underclothes

The class comes from coverage alone. ACE reads it the same way (`CoverageMaskHelper`,
CoverageMask.cs:31-48; Monster_Inventory.cs:40-51):

| class | coverage | in the suit by default | steel | ACE |
|---|---|---|---|---|
| underclothes (shirt, pants, raiment) | only `Underwear*` bits | yes | never: Clothing that is not extremity-only, and no AL | RecipeManager_New.cs:277; LootGenerationFactory_Clothing.cs:170-178 |
| extremity clothing (cap, gloves, shoes) | exactly one of head, hands, feet | no (the user's rule, an option) | yes, if it has AL and workmanship | RecipeManager_New.cs:270, 277 |
| outer clothing (robes, tabards) | any `Outerwear*` bit | no (not underclothes) | no | RecipeManager_New.cs:277 |
| cloak | 0x20000 | its own slot | no | - |

Loot underclothes carry cantrips (spell code 12, LootGenerationFactory_Spells.cs:488-519) and at
tier 8 a damage or damage resist rating. That is why they belong in a suit.

### 2.5 Tailoring: reducing multi-slot armour

Tools (world DB names; wcids at Tailoring.cs:25-33; sold by 12 shop rows in the local world):

| tool | wcid | what it does to `ValidLocations` (in this order, first match wins) | ACE |
|---|---|---|---|
| Armor Main Reduction Tool | 42622 | has chest: chest; else has upper arms: upper arms; else has abdomen: abdomen | Tailoring.cs:401-418 |
| Armor Lower Reduction Tool | 44879 | has chest: refused; else upper arms: lower arms; else upper legs: lower legs; else both lower legs and feet: feet | Tailoring.cs:420-440 |
| Armor Middle Reduction Tool | 44880 | has upper legs: upper legs | Tailoring.cs:442-448 |

| requirement or effect | ACE |
|---|---|
| Target must be loot-generated (`ItemWorkmanship` set), else refused | Tailoring.cs:389-394 |
| Not retained ("use Sandstone Salvage ... first"), not society armour, both in the player's own inventory | Tailoring.cs:118-134; WorldObject.cs:1085 |
| No matching rule: refused, nothing changes | Tailoring.cs:451-455 |
| Only `ValidLocations` and `ClothingPriority` change (to the one outer bit, or `Feet`). Spells, armour level, ratings, set, tinks and workmanship are kept | Tailoring.cs:405-447, 459 |
| The Armor Tailoring Kit moves *appearance* between pieces of the same coverage. It changes no stats and is irrelevant to the builder | Tailoring.cs:196-275, 487-512 |

Applying the tools repeatedly reaches these shapes. The builder computes them as a closure: apply
each tool to each reached shape until nothing new appears. It never uses this table directly:

| shape | reachable (steps) |
|---|---|
| coat, hauberk, cuirass, cowl (any with chest) | chest (1) |
| robe or tattoo (chest and upper legs) | chest (1, main), upper legs (1, middle) |
| leggings (abdomen, upper, lower legs) | abdomen (1, main), upper legs (1, middle), lower legs (1, lower) |
| leg pair (upper, lower legs) | upper legs (1, middle), lower legs (1, lower) |
| sleeves (upper, lower arms) | upper arms (1, main), lower arms (1, lower) |
| pauldrons (upper arms) | lower arms (1, lower): a single-slot piece moves |
| tassets (upper legs) | lower legs (1, lower) |
| lower legs and feet | feet (1, lower) |
| girth, breastplate, bracers, greaves, helm, gauntlets, boots | nothing new |

Every reduced shape covers fewer slots, so it carries less armour in total (§4: armour counts per
slot covered). That is why tailoring is used only when it buys a wanted family or a rating.

### 2.6 How spells stack

| rule | ACE / source |
|---|---|
| An equipped item casts each of its spells: Creature and Life spells on the wearer; Item-school spells of the "item category" kinds (attack, damage, defence, speed, mana conversion, spell damage auras) on the wearer; every other Item-school spell on the item itself | Creature_Magic.cs:98-130; Spell.cs:337-352 |
| The spells' activation needs the wearer's Arcane Lore at least the item's `ItemDifficulty`, its `ItemSkillLimit` skill at least `ItemSkillLevelLimit`, and the right heritage | Player_Inventory.cs:324-336; WorldObject_Use.cs:204-228, 315-322 |
| Enchantments are layered per spell category, and what takes effect is the top layer: the highest `PowerLevel` (ties to level-8 self auras, then set spells, then the newest) | EnchantmentManager.cs:134-160; ACE.Entity/Models/PropertiesEnchantmentRegistryExtensions.cs:141-158 |
| Different categories with the same stat add up, so cantrips (their own categories) stack on top of the player's buffs | PropertiesEnchantmentRegistryExtensions.cs:197-230; docs/game/mechanics.md §1 "Enchantments" |
| Cantrip tiers are one category at rising power: Strength 261 is Minor 5, Major 15, Epic 25, Legendary 35; Armor 379 is 20, 40, 60, 80 | portal DAT spell table |
| Names do not identify families. 367 of 5359 spell names are shared by several ids, Blood Thirst and Spirit Thirst share category 323, and category 403 holds two "Epic Slashing Ward" spells (powers 20 and 50) | portal DAT spell table |

So "the suit covers family F at tier T" means: some worn item whose spells activate carries a
spell on the wearer in category F with power at least T's power. A second source of F adds
nothing. An item spell in a category the player also casts (an old-style "Strength Self VI" on
jewellery, category 1) competes with the player's own buff and usually loses to it. The picker
offers it, but warns (§11 Q8).

### 2.7 Ratings

| rule | ACE |
|---|---|
| Gear ratings are item ints: damage 370, damage resist 371, crit 372, crit resist 373, crit damage 374, crit damage resist 375, healing boost 376, nether resist 377, life resist 378, max health 379, PK damage 383, PK damage resist 384, overpower 388, overpower resist 389 | ACE.Entity/Enum/Properties/PropertyInt.cs:584-625 |
| Equipping adds the item's ten summed ratings (370-376, 379, 383, 384) to a running total, with no cap | Creature_Equipment.cs:215-246, 266-276 |
| The total joins enchantments and augmentations, for example damage = base + gear + enchantments - weakness + augmentations | Creature_Rating.cs:201-226 |
| A positive rating multiplies by (100 + r) / 100, a resist by 100 / (100 + r) | Creature_Rating.cs:29-59 |
| Loot gets a rating only at tier 8, with a 25 % chance: armour with AL gets crit damage or crit damage resist 1-2, clothing and cloaks damage or damage resist 1-3, jewellery healing boost or max health 1-3, and the item then needs level 180 to wield | LootGenerationFactory_Clothing.cs:246-293; Factories/Tables/GearRatingChance.cs:14-31 |

Ratings are linear and uncapped, so a suit's rating is the plain sum of its pieces'.

### 2.8 Wielding, moving and sets

| rule | ACE |
|---|---|
| Up to four wield requirements, all needed: skill (buffed), raw skill, attribute, raw attribute, vital, level, training, heritage, ... | Player_Inventory.cs:2080-2228 |
| Heritage-specific armour, and `AllowedWielder` items, are refused to others | Player_Inventory.cs:2084-2104 |
| Attuned items cannot be given to another player | Player_Inventory.cs:3278-3283 |
| A set's spells come from the count of equipped pieces with that `EquipmentSetId` (a multi-slot piece counts once; levelling sets count summed item levels), capped at the set's highest tier | WorldObject_Set.cs:149-181 |
| Loot sets roll at tier 6+ on pieces with AL and an outer bit | Factories/Tables/EquipmentSetChance.cs:41-55; LootGenerationFactory_Clothing.cs:94-95 |
| Appraised armour level includes the item's active enchantments (Impenetrability) | Network/Structure/AppraiseInfo.cs:407-408 |

## 3. What the client knows, and what it must learn

The Items window's data is `ac_client::holdings::HoldingRecord` (one per item per character,
mules included, persisted per world under the cache dir and shared on the bus), the owned twin of
`ac_loot::items::ItemStats`.

| fact | have it? | source | change |
|---|---|---|---|
| `valid_locations`, `wielded`, `workmanship`, `material`, `wcid`, `item_type` | yes | WeenieDesc (`ItemStats::of`) | none |
| coverage (`ClothingPriority`) | **no**: read and dropped at crates/ac-world/src/object.rs:451-453 | WeenieDesc flag `PRIORITY` 0x40000 (WorldObject_Networking.cs:141-142, 772-773); for worn items also `WieldedEntry.priority` | keep it as `WorldObject.coverage`, carry to `ItemStats` and `HoldingRecord` |
| spells | **names only** (`spells: Vec<String>`), and names are not unique (§2.6) | appraisal spell list (`Appraisal.spells`, ids) | add `spell_ids: Vec<u32>`; old snapshots get them on the next appraisal (`holdings.request`) |
| armour level, wield requirements, tinks, attuned, bonded, mana, spellcraft | yes | appraisal | none |
| gear ratings 370-389 | **no** | appraisal ints (all `[AssessmentProperty]`) | add a small `ratings` map |
| set id 265, item level / XP style 320 | **no** | appraisal ints | add |
| activation: `ItemDifficulty` 109, `ItemSkillLimit` (DID 37), `ItemSkillLevelLimit` 115, `HeritageGroup` 188, `HeritageSpecificArmor` 324 | **no** | appraisal | add |
| retained (bool 91) | folded into `unsellable` | appraisal | keep it separately: it blocks tailoring |
| the wearer's level, skills (base and buffed), attributes, heritage, aetheria unlocks | for logged-in sessions only (`World.stats`) | PlayerDescription | add a `sheet` to `CharacterHoldings`, so an offline wearer can be dressed |
| spell category, power, school | in the DAT, not on items | `ac_formats::spell_table` (`category`, `power`, `school`) | looked up at build time |
| set tiers | in the DAT | `SpellTable.spell_sets` (tier -> spell ids) | looked up at build time |

Everything new is an additive `#[serde(default)]` field, so older snapshot files still load. An
item that has not been appraised has slots and coverage but no spells or ratings. The builder
lists those, and its Refresh asks online holders to appraise them (the existing
`holdings::REQUEST_TOPIC`).

## 4. The model

- **Slots** `S`: the 27 bits of §2.1. The player's allowed set is `A ⊆ S`. The Shirt and Pants
  check-boxes stand for their under bits.
- **Item** `i`: holder (server, account, character, guid), spells `σ(i)` as (category, power,
  on-wearer) triples, a ratings vector `g(i) ∈ Z^14`, armour level `al(i)`, set id, wield and
  activation requirements, and flags (attuned, retained, loot-generated).
- **Fit** `f` (a placement): an item in one shape. Its slot mask `occ(f)` is the coverage of
  the original or a reduced shape, or a single location bit from `ValidLocations` for jewellery
  (a ring gives two fits, left and right). It also records the tools used, `steps(f)`. A fit
  exists only if `occ(f) ⊆ A`, the item passes the wearer filter (wield requirements, heritage,
  attuned-elsewhere, the clothing class options) and, if reduced, the tailoring requirements.
- **Wanted family** `j`: (category `c_j`, power `w_j`). A fit's level for `j` is the highest
  power its item has in `c_j` among on-wearer spells. It counts only if the item's activation
  requirements pass for the wearer.
- **Suit** `X`: a set of fits with pairwise disjoint `occ`, and at most one fit per item.
- **Achieved** `L_j(X) = max_{f ∈ X} level_j(f)`: the category max of §2.6.
- **Ratings** `G(X) = Σ g(i)` over the suit's items: plain sum (§2.7).
- **Armour** `AL(X) = Σ_f al(f) · |occ(f) ∩ outer slots|`, armour per body slot covered, so a
  coat on three slots counts three times and its chest-only cut once.

**Objective**, compared in order (lexicographic), per §11 Q5:

1. the number of wanted families at full power (`L_j ≥ w_j`), maximised;
2. partial credit: the sum over the rest of the tier rank reached (rank of `L_j` among the
   category's distinct powers), maximised;
3. the shortfall against rating minimums, `Σ_r max(0, min_r - G_r)`, minimised;
4. the weighted rating sum `Σ_r weight_r · G_r`, maximised;
5. `AL(X)`, maximised;
6. tailoring steps, minimised;
7. items that must be given by another character, minimised (the wearer's own first);
8. a fixed order by slot bit and guid, so equal suits always come out the same.

Set spells are reported but are not counted toward cover in v1 (§11 Q7). Counting them would make
a family's providers depend on how many set pieces are already chosen, which the bounds below do
not model.

## 5. What kind of problem this is

- **Set cover** with wanted families as the elements and items as the sets. If every item had its
  own slot, the suit would be exactly a minimum set cover, which is NP-hard. Vertex cover, the
  user's guess, is the special case of set cover where each element lies in exactly two sets.
  Here a family may be carried by any number of items, so it is the general case.
- On top of that, **set packing**: the slots. A fit claims its slots, and no slot is claimed
  twice. This is Knuth's exact-cover setting, with the slots as "secondary columns" (at most
  once). The wanted families are columns that must be covered *at least* once, not exactly once.
  The search is therefore Algorithm X with that one change, and Knuth's "choose the column with
  fewest options" is the "rarest spell first" ordering.
- Ratings add a knapsack-like linear objective, and the "one fit per item" rule is a second
  packing constraint (per item).
- **Size.** With the slots fixed at 27, a suit has at most about 21 items, so brute force is
  polynomial in theory (`n^21`) and useless in practice. With `r` wanted families, a DP over
  (slots used, families covered) has `2^27 · 2^r` states: also useless as a table, though only a
  tiny fraction is reachable. What makes an exact answer cheap in practice is that after pruning
  only a few hundred fits matter, and slot conflicts cut every branch hard.
- An **ILP** states it in a few lines: binary `x_f`; `Σ_{f ∋ s} x_f ≤ 1` per slot;
  `Σ_{f of i} x_f ≤ 1` per item; `y_j ≤ Σ_{f covers j} x_f`; rating rows; a weighted objective.
  §6.8 explains why the plan still writes the search by hand.

## 6. The solver

### 6.1 Fits from items

For each item on the wearer's world (`HoldingsStore::on_server`):
1. Filter. Keep armour, underclothes, jewellery, cloaks and aetheria (plus extremity clothing,
   robes or weapons when their option is on). Drop attuned items held by anyone but the wearer
   (Player_Inventory.cs:3278-3283), items whose wield requirements the wearer's sheet fails, and
   items that are not appraised. Every dropped item is kept in an `excluded` list with its reason.
2. Shapes. With coverage, the original shape plus the tailoring closure of §2.5 (only for
   loot-generated, unretained, non-society items, and only when tailoring is allowed). Without
   coverage, one fit per location bit in `ValidLocations ∩ A`.
3. Values. Spells are mapped through the DAT spell table to (category, power, on-wearer). Only
   categories some wanted family names are kept, as a level per family. Ratings and armour are
   taken as appraised.

There are 3 to 6 fits per item, so a few thousand items give about 10-20 k fits, in microseconds.

### 6.2 Pruning

- **Nothing to add.** A fit with no wanted family, no asked rating and no armour is dropped.
  Fills that bring only armour stay, but compete under the dominance rule.
- **Dominance with capacity.** Let `U(x)` be the union of the slots of all of item x's fits. Item
  x can be dropped when there are at least `|U(x)|` other items y such that every fit of y lies
  inside `U(x)`, and every fit of x has a fit of y with a subset of its slots that is at least as
  good on every term of the objective: each family level, each rating, armour on its slots, steps
  and gives no worse. *Proof:* every suit's fits inside `U(x)` are disjoint, so at most `|U(x)|`
  of them are used, and x is one. So some dominating y is unused, and x can be swapped for y's
  matching fit with no new conflict and no loss. This is the step that turns 300 identical "Minor
  Strength" rings into 2 rings, and many look-alike breastplates into the few that matter.
- **Bitsets.** Fits are renumbered `0..m`. For each slot, `on_slot[s]` is the bitset of fits
  using `s`. For each item, `same_item[i]` holds its fits. For each wanted family, `full[j]` holds
  the fits that reach `w_j`. A node keeps `dead`, the fits now impossible. Choosing f sets
  `dead |= ∪_{s ∈ occ(f)} on_slot[s] | same_item[item(f)]`. With `m ≤ 2048` that is 32 words per
  bitset.

### 6.3 Cover search (Algorithm X with "at least once")

A depth-first search. Its state is the used slots, `dead`, the levels reached, the families given
up, and the running ratings and armour:

1. Take the open family (not at full and not given up) with the fewest live full providers,
   `popcount(full[j] & !dead)`: the rarest spell first. If none is open, go to the fill (6.4).
2. Branch on each live provider f of j, best first (most open families it completes, then the
   objective's later terms): apply f and recurse.
3. Then one more branch: *give up j*. A provider may exist, but using it can cost two other
   families.
4. Bound before each branch. The upper bound on the full count is the families already full plus
   the open families that still have a live provider. The other terms are bounded as in 6.4. The
   whole bound tuple is compared lexicographically with the incumbent (the k-th best when
   alternatives are asked for). The branch is cut when the bound is not strictly better. This is
   valid because each term's bound is an upper bound, and a tuple that is no greater in every term
   is no greater lexicographically.
5. A transposition table keyed by (used slots, levels, given-up set, the used items among those
   with several disjoint fits) stores the best bound proven below each key. With the last part of
   the key included, a hit is exact.

Once a full cover has been found, every give-up branch is cut at once, because its bound is one
short. A full cover is exactly what players ask for, and then the search spends its time only
on ratings and armour.

### 6.4 Filling the rest (the per-slot memo)

At a cover leaf the free slots (often 8 to 15) are filled to maximise the same objective. The
search takes the lowest free slot and branches over each live fit containing it, or leaving it
empty. Its bound is a relaxation: for each free slot, the best of `value(f) / |occ(f)|` over the
live fits on it. That bound is memoised by the free-slot mask: `2^free` entries, 32 k at 15 free
slots, shared across leaves through the cover search's table. The fill also raises given-up
families to partial levels, and those levels count in term 2.

This finds the optimum. Every optimal suit contains, for each covered family, a fit the cover
search branched on (induction on the branching), and the fill enumerates every completion of the
rest that the bound does not cut.

### 6.5 Alternatives

- **Top k** (default 5): the incumbent is a list of the k best suits that differ by at least one
  item. A branch is cut only against the k-th.
- **Per-piece swaps**: for each piece of the best suit, the other live fits that fit its freed
  slots and keep every full family. The window shows them as "or: ...".

### 6.6 Running it

The search runs on its own thread with a snapshot of its inputs. It takes a cancel flag and a node
budget (default 10 million) and sends progress and every new incumbent back. A search stopped by
its budget or by Cancel returns its best suit marked **best found, not proven**. A finished one is
marked **proven best**. It never runs on the frame thread.

### 6.7 Cost estimates (to be measured, §10 T15)

| stage | size | cost |
|---|---|---|
| fits | n items × 3-6 | ~20 k fits for 5000 items; < 10 ms |
| pruning | per slot-shape class, a Pareto front over (family levels, ratings, armour) | ~10^6 comparisons; leaves m ≈ 100-600 fits (estimate) |
| node | bitset updates over `m/64` words per slot touched | ~0.1-1 µs |
| cover search | worst `O(b^d)`, b live providers of the rarest family, d ≤ min(r, 21) | estimate 10^3-10^6 nodes for r ≤ 30: under a second |
| fill memo | `2^free` per mask, shared | ≤ 32 k entries at 15 free slots |

The worst case is still exponential. Many look-alike multi-slot pieces with disjoint cuts and
many rare families could make it so, and the budget and "not proven" mark handle that.

### 6.8 An ILP crate or a hand-written search?

Write it by hand. The model is tiny (a few hundred binaries after pruning). The lexicographic
objective needs either big-M weights, which overflow with 14 ratings, or one ILP solve per level.
The capable solvers are C or C++ (HiGHS, CBC) and would add a native build to CI and to a disk that
is already tight. The pure-Rust ones (`microlp` through `good_lp`) are basic at branching. A
hand-written search also gives what the window needs: progress, cancel, k-best, exclusion reasons
and a deterministic tie order. Keep the model build (`fits`, `prune`) separate from `search`, so an
ILP back end could be plugged in later behind a trait if a real case needs it. The tests check the
search against a brute-force oracle, not against a solver.

## 7. Where it lives

| part | where | depends on |
|---|---|---|
| the solver: pure, no server, no I/O | new crate `crates/ac-suit` | `ac-world` (equip bits) only; spell facts are passed in |
| the adapters: `HoldingRecord` and sheet to `ac_suit::Item` and `Wearer`, spell table to `SpellFacts` | `crates/ac-client/src/holdings.rs` (next to the records) | ac-suit, ac-formats |
| the window | `crates/ac-plugin/src/panels/suit_builder.rs`, opened from the Items window ("Build a suit") and the menu | ac-suit, ac-client |
| saved briefs | the panel's `Settings` (`load`/`save`), named presets | - |

Modules of `ac-suit`. The leaf names are new in the workspace:

| module | holds |
|---|---|
| `slots.rs` | `Slots(u64)`, the 27 bits, CoverageMask and EquipMask mapping, player-facing groups (Shirt, Pants) |
| `cut.rs` | the three reduction tools as `Cut::{Main, Lower, Middle}` and the closure `reach_shapes` |
| `fits.rs` | `Item` to `Fit`s, the wearer filter, `Excluded` reasons |
| `prune.rs` | dominance with capacity, renumbering, bitsets |
| `search.rs` | the cover search, transposition table, budget |
| `fill.rs` | the per-slot fill and its memo |
| `score.rs` | `Score` (the lexicographic tuple), bounds |

Sketch of the API (names follow the root `CLAUDE.md`: no `Request` or `Want`, both of which
already exist):

```rust
pub struct Brief { pub spells: Vec<SpellGoal>, pub allowed: Slots, pub ratings: Vec<RatingGoal>, pub options: Options }
pub struct SpellGoal { pub category: u32, pub power: u32 }            // shown as "Legendary Strength"
pub struct RatingGoal { pub rating: Rating, pub min: i32, pub weight: i32 }
pub struct Options { pub tailoring: bool, pub extremity_clothing: bool, pub robes: bool,
                     pub hands: bool, pub sources: Sources, pub alternatives: usize, pub budget: u64 }
pub fn build_suits(items: &[Item], wearer: &Wearer, facts: &SpellFacts, brief: &Brief,
                   stop: &AtomicBool, progress: &dyn Fn(Progress)) -> Outcome;
pub struct Outcome { pub suits: Vec<Suit>, pub proven: bool, pub nodes: u64, pub excluded: Vec<(ItemKey, Excluded)> }
pub struct Suit { pub pieces: Vec<Piece>, pub spells: Vec<Covered>, pub ratings: Ratings,
                  pub armor: u32, pub sets: Vec<(u32, u32)>, pub score: Score }
pub struct Piece { pub item: ItemKey, pub slots: Slots, pub cuts: Vec<Cut>, pub given_by: Option<ItemKey> }
pub enum Covered { Full { goal: SpellGoal, by: ItemKey }, Partial { goal: SpellGoal, power: u32, by: ItemKey }, Missing { goal: SpellGoal } }
```

## 8. The window

- **Brief** (left):
  - The wearer: a character on this world, online or not.
  - Spells: a search over the categories that cantrips and item spells use, each with a tier
    picker showing the category's powers as tier names.
  - Allowed slots: a paper-doll grid of the 21 slots.
  - Ratings: each with a minimum and a weight.
  - Options: tailoring, extremity clothing, robes, hands, sources (the wearer only / all
    characters / mules too), and the number of alternatives.
  - Build and Cancel, and a progress line ("812 k nodes, best: 11/12 spells, proven" or "best
    found").
- **Result** (right):
  - A spell strip: one chip per wanted family. Green for full, naming the piece. Amber for
    partial ("Epic of Legendary"). Red for missing, with "no item carries it" or "carried only by
    X, which cannot fit".
  - Rating totals against their goals, and armour per slot.
  - The suit table: slot(s) | item | held by (character, pack or worn, mule mark, snapshot age) |
    tailoring ("Armor Lower Reduction Tool: lower legs") | wanted spells it brings | other spells |
    ratings | AL | set.
  - Alternatives as tabs, each shown as changes against the first suit.
- **Footer**:
  - Tools needed against tools held (§2.5).
  - Gives needed: "Deliver from mules" puts the pieces on mules on the existing mule delivery
    (`mules::DELIVER_KEY`, as the Items window does). Pieces on other characters are listed for
    the player to hand over.
  - "Copy as text".
  - A folded **Not considered** list: counts by reason (not appraised, wield level 180 > 150,
    Arcane Lore too low for its spells, attuned on another character, stale snapshot), with
    Refresh.

The builder never tailors, gives or equips anything by itself in v1 (§11 Q10).

## 9. Build steps (each its own commit)

1. ac-world: keep `ClothingPriority` from the WeenieDesc as `WorldObject.coverage`; unit test on
   a captured CreateObject.
2. ac-loot `ItemStats` and ac-client `HoldingRecord`: `coverage`, `spell_ids`, `ratings`,
   `set_id`, activation limits, `retained`, all `serde(default)`; tests that old snapshot JSON
   still loads.
3. `CharacterHoldings.sheet` (level, skills base and buffed, attributes, heritage, aetheria
   flags).
4. `crates/ac-suit` with the modules of §7 and the tests of §10; the root `CLAUDE.md` crate table
   gains its row.
5. Adapters in `holdings.rs`; a data test that cantrip families resolve.
6. The `suit_builder` window, the Items window button and the menu entry; `docs/plugins.md` if
   the window is listed there.

## 10. Test plan

Hand-made instances in `ac-suit` (no data). Each has a known optimal suit. Wanted families use
real categories: A = Strength (261), B = Endurance, C = Coordination, all at Legendary power
unless stated.

| # | instance | expected |
|---|---|---|
| T1 | one ring with A; A wanted | the ring on the left finger (lower bit first), A full |
| T2 | rings with Minor A (5) and Epic A (25); Major A (15) wanted | the Epic ring alone covers it; the Minor ring is not needed |
| T3 | only Epic A exists; Legendary A wanted | Partial (Epic of Legendary); term 2 credits it |
| T4 | **tailoring needed**: leggings L (abdomen, upper and lower legs, loot-generated, AL 600, A); girth G (abdomen, AL 500, B); tassets T (upper legs, AL 400); A and B wanted | G on abdomen, L cut to lower legs by the Lower tool (1 step), T on upper legs; A and B full, armour 1500. Untailored, L and G conflict; cutting L to upper legs instead gives 1100 |
| T5 | same with tailoring off | A or B missing; nothing is cut |
| T6 | **a coat never becomes sleeves**: coat (chest and arms, AL 500, A); breastplate (chest, AL 400, B); sleeves (arms, AL 500); A and B wanted | the untailored coat (armour 1500), A full, B missing; no suit puts the coat on the arms |
| T7 | **a single-slot piece moves**: loot pauldrons P (upper arms, A); quest pauldrons Q (upper arms, no workmanship, B); A and B wanted | Q on upper arms, P cut to lower arms by the Lower tool |
| T8 | underclothes conflict: kimono top (under chest, abdomen and arms, A); pants (under abdomen and legs, B); necklace (B); A and B wanted | kimono and necklace; kimono and pants are never in one suit |
| T9 | two finger slots: rings with A, B and C, a bracelet with C; A, B and C wanted | rings A and B on the fingers, the bracelet on a wrist |
| T10 | one item, one use: leggings with damage rating 3 and no other rating source; damage rating minimum 6 | the leggings once, untailored; shortfall 3 (never two cuts of one item) |
| T11 | wearer filter: a level-180 piece for a level-150 wearer; a piece with Arcane Lore difficulty above the wearer's | the first excluded with "wield level"; the second may be worn for armour or ratings, but its spells cover nothing |
| T12 | an attuned piece with A on a mule, and the same on the wearer | only the wearer's is considered |
| T13 | cloth gloves with A, extremity clothing off, then on | missing, then covered |
| T14 | **oracle**: random instances (≤ 8 items, ≤ 6 slots, ≤ 4 families, shapes from §2.3, random tools) | `build_suits` equals exhaustive enumeration of all fit subsets, with pruning on and off |
| T15 | **scale** (`#[ignore]`, timed): 5000 synthetic items with §2.3's shape frequencies and random cantrips, 12 and 30 wanted families | finishes proven within the default budget; nodes and time printed, the §6.7 estimates updated with the measured numbers |
| T16 | data test (`#[ignore = "needs AC_DATA_DIR"]`): spell facts | Minor to Legendary Strength share 261 at 5/15/25/35; Blood Thirst and Spirit Thirst share 323 |
| T17 | sets: three pieces of one set with A on none | the suit reports the set tier reached; cover unchanged |

The closure of §2.5 gets its own table test in `cut.rs`, one row per shape of §2.3.

## 11. Open questions

1. **Extremity clothing.** ACE lets steel onto cloth caps, gloves and shoes, and never onto
   shirts or pants (§1, item 1). Should extremity clothing stay out?
   *Recommendation:* keep your rule as the default (head, hands and feet from armour), as an
   option, with the corrected reason in its tooltip.
2. **"Clothing must cover all slots".** Must a suit always wear a full shirt and pants (all six
   under slots), or are underclothes just allowed?
   *Recommendation:* allowed, not forced. The fill puts them on anyway when they carry anything
   wanted or a rating. A "full underclothes" option can force it.
3. **Weapons and shield.** Include the main and off hand?
   *Recommendation:* off by default (autoplay chooses weapons per fight). An option for casters
   who want an orb's cantrips counted.
4. **Aetheria.** Fill the sigils?
   *Recommendation:* yes, the ones the wearer has unlocked, with their sets reported.
5. **Order of goals.** Spells, then rating minimums, then rating weights, then armour, then fewer
   tailoring steps, then fewer gives (§4).
   *Recommendation:* this order. Should rating minimums instead come before spells?
6. **Item-self spells** (Impenetrability, banes on armour).
   *Recommendation:* out of v1, since autoplay casts item buffs on armour anyway. Later, an option
   "every armour piece carries Impenetrability ≥ T" as a per-piece filter.
7. **Set bonuses.**
   *Recommendation:* v1 reports the set tier each suit reaches. v2 lets set spells cover wanted
   families, which needs set-aware bounds.
8. **Families the player also casts** (category 1 "Strength Self" on old jewellery competes with
   the player's own buff).
   *Recommendation:* offer cantrip categories first in the picker. Allow the rest, with a warning
   that a self-buff of higher power replaces them.
9. **Sources.**
   *Recommendation:* every character on this world, mules included. Prefer the wearer's own items
   as a tie-break. Flag snapshots older than a day, and leave out attuned items held by others.
10. **Acting on the result.** Should the builder also gather (deliver), tailor and equip?
    *Recommendation:* v1 gathers from mules through the existing delivery and lists the rest. It
    never uses a tool or equips: a reduction is permanent.
11. **Buffed-skill wield requirements.** ACE checks `Skill` requirements against the buffed value
    (Player_Inventory.cs:2133-2138).
    *Recommendation:* judge against the last-seen buffed value and mark such pieces "needs buffs
    to wear". Judge `RawSkill` against the base.
12. **Tools.** Must the player hold the reduction tools for a cut to be suggested?
    *Recommendation:* no. Suggest the cut and show tools needed against held, since shops sell
    them.
