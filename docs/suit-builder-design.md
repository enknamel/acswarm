# Suit Builder design

Status: designed and approved 2026-11-20 (branch `suit-builder-design`, from main `e4ee8eda`);
the user's answers are in §1.1 and replace the open questions they settled. ACE citations are under
`reference/ext/ACE/Source/ACE.Server/` unless they name `ACE.Entity`; world-database counts are
from the local ACE world (base v0.8.8, patch v0.9.296), and spell facts from the portal DAT's spell
table (`0x0E00000E`, 6266 spells, 139 equipment sets).

**Summary.** The Suit Builder takes a character to dress (the wearer), a list of requirements and
the slots the player allows, and picks from every character's holdings on the world, mules
included, armour, full-coverage underclothes, jewellery, cloak, trinket and aetheria that meet
*every* requirement. Requirements are spell families each at a tier ("Legendary Strength"), rating
minimums ("Damage Rating ≥ 10") and set piece counts ("Summoner ≥ 5"); a set's bonus spells at the
count reached count toward the families. All of them are hard: a request no suit meets answers
"no suit" and names the requirements that block it. Among the suits that meet everything it prefers
the most armour, then the fewest tailoring steps, then the fewest gives. Allowed slots are an upper
bound; a suit may leave any of them empty. Multi-slot armour enters as every shape the three
reduction tools can cut it to, and a suit says which tool to use on which piece. Under ACE's rules a
family is a spell *category*, and only the strongest spell of a category on the wearer counts. Two
items can be worn together only when their coverage masks do not overlap. Ratings add up with no cap.
The problem is set cover inside set packing (each body slot used at most once), NP-hard in general.
At the game's size (about 21 slots, a few dozen requirements) a hand-written exact search solves
it: include/exclude branching on the requirement with the fewest live providers, bitsets, dominance
pruning and per-slot bounds. It lives in a new pure crate, `ac-suit`, with no server and no DAT,
tested on small hand-made suits; the window opens from the Items window.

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

### 1.1 Decisions (the user, 2026-11-20)

- "I trust this analysis": the corrections above and the recommendations of the first draft's open
  questions stand, except where the answers below change them. They are listed in §11.
- **Any subset of the allowed slots.** "Suits MAY use up to the listed slots the player requests
  or fewer slots." Allowed slots are an upper bound; no slot has to be filled.
- **Full-coverage clothing only.** "Shirts must cover arms, pants must cover lower legs": a shirt
  counts only if it covers the under chest, upper arms and lower arms, pants only if they cover the
  under abdomen, upper legs and lower legs (§2.4).
- **Every requirement is hard.** "If player says it must have a minimum of +10 Damage Rating then
  all requirements must be met." Spell families at their tier, rating minimums and set counts are
  all constraints. No suit meeting them all: the answer is "no suit" and the blocking requirements,
  never a partial best.
- **Set counts are requirements.** "I need 5 pieces of Summoner and 4 pieces of Hearty": a set id
  with a minimum count, and the spells the set grants at the count reached count toward families.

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
| full-coverage underclothes (shirt, pants, raiment) | only `Underwear*` (and `Unknown`) bits, holding all of shirt 0x68 or all of pants 0x16 | yes | never: Clothing that is not extremity-only, and no AL | RecipeManager_New.cs:277; LootGenerationFactory_Clothing.cs:170-178 |
| partial underclothes (tunic, doublet, breeches) | underclothes bits missing an arm or a lower leg | no (§1.1) | never | - |
| extremity clothing (cap, gloves, shoes) | exactly one of head, hands, feet | no (the user's rule, an option) | yes, if it has AL and workmanship | RecipeManager_New.cs:270, 277 |
| outer clothing (robes, tabards) | any `Outerwear*` bit | no (not underclothes) | no | RecipeManager_New.cs:277 |
| cloak | 0x20000 | its own slot | no | - |

Loot underclothes carry cantrips (spell code 12, LootGenerationFactory_Spells.cs:488-519) and at
tier 8 a damage or damage resist rating. That is why they belong in a suit.

**Full coverage** (§1.1): a shirt must hold under chest, upper arms and lower arms (0x08 | 0x20 |
0x40 = 0x68); pants must hold under abdomen, upper legs and lower legs (0x10 | 0x02 | 0x04 = 0x16).
A raiment (0x7E) holds both. The rule leaves loot plenty. Every clothing weenie the loot tables
roll (Factories/Tables/Wcids/ClothingWcids.cs:18-102), by its coverage in the world database:

| loot weenie | coverage | full? |
|---|---|---|
| shirt, shirtbaggy, shirtflared, shirtloose, shirtpuffy, shirtviamontfancy, shirtviamontpoet, smock | 0x68 | yes, shirt (8) |
| pants, pantaloons, pantsbaggy, pantsflared, pantsloose, trousers, leggingsviamont | 0x16 | yes, pants (7) |
| tunic, tunicbaggy, tunicflared, tunicloose, tunicpuffy | 0x28 (no lower arms) | no |
| doublet, jerkin, shirtviamontvest | 0x08 (chest only) | no |
| breechesbaggy, breechesloose, breecheswide | 0x13 (no lower legs) | no |
| caps, gloves, shoes, cowl | extremity | extremity clothing (§1, item 1) |

A full shirt (0x68) and full pants (0x16) never overlap: the shirt leaves the under abdomen to the
pants. A shirt that also covers it (the kimono top, 0x78) is full but conflicts with every full
pants, which the packing rule handles.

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
| robe or tattoo (chest and upper legs) | chest (1, main), upper legs (1, middle), lower legs (2, middle then lower) |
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
offers it, but warns (§11, item 8).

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
| A count between two defined tiers takes the spells of the tier below it; each tier lists its whole spell set, not an addition to the one before | ACE.DatLoader/Entity/SpellSet.cs:19-35 |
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

- **Slots** `S`: the 27 bits of §2.1, a `u64`: coverage bits as ACE sends them in the low 32
  (the cloak's 0x20000 among them), and neck, wrists, fingers, trinket, the three sigils, main and
  off hand in bits 32-42. The player's allowed set is `A ⊆ S`, an upper bound (§1.1).
- **Gear** `i` (an item as the builder sees it): holder, slots (`ValidLocations`, coverage), item
  type, spells as (category, power, on-wearer) triples, ratings, armour level, set id and weight
  (1, or the item level for a levelling set), wield and activation requirements, and flags
  (attuned, retained, loot-generated).
- **Fit** `f`: a gear in one shape. Its slot mask `occ(f)` is the coverage of the original or a
  reduced shape, or a single location bit for jewellery (a ring gives two fits, left and right).
  It records the tools used, `steps(f)`, and whether another character must give it, `gives(f)`.
  A fit exists only if `occ(f) ⊆ A`, the gear passes the wearer filter (§6.1) and, if reduced, the
  tailoring requirements.
- **Requirements** `R`, all hard (§1.1):
  - family `(c, w)`: some spell on the wearer in category `c` with power ≥ `w`, from a worn gear
    whose activation passes, or from a set bonus at the count reached;
  - rating `(r, min)`: `Σ g_r ≥ min` over the suit's gear;
  - set `(s, n)`: the suit's count for set `s` ≥ `n`.
- **Suit** `X`: fits with pairwise disjoint `occ`, at most one fit per gear, meeting every
  requirement. Set bonuses are evaluated at the counts `X` reaches (§2.8), including sets nobody
  asked for, since their spells may cover a family.
- **Score**, among suits (compared in order):
  1. armour `Σ_f al(f) · |occ(f) ∩ outer slots|`, maximised: armour per body slot covered, so a
     coat on three slots counts three times and its chest-only cut once;
  2. tailoring steps, minimised;
  3. gives, minimised (the wearer's own gear first);
  4. the search's fixed order (slot bit, then the order gear arrived in), so equal suits always
     come out the same.
- **No suit**: when no `X` exists, the answer names a minimal blocking set of requirements (§6.5).

## 5. What kind of problem this is

- **Set cover** with the required families as the elements and gear as the sets. If every gear
  had its own slot, the suit would be exactly a set cover. Vertex cover, the user's guess, is the
  special case where each element lies in exactly two sets; here a family may be carried by any
  number of items, so it is the general case. With all requirements hard the question "is there a
  suit" is the decision version, NP-complete in general.
- On top of that, **set packing**: the slots. A fit claims its slots, and no slot is claimed
  twice. This is Knuth's exact-cover setting, with the slots as "secondary columns" (at most
  once) and the requirements as columns covered *at least* once (a set count: at least `n` times;
  a rating: weighted at least `min`). Choosing the requirement with the fewest live options first
  is Knuth's ordering.
- "One fit per gear" is a second packing constraint (per item).
- **Size.** With the slots fixed at 27, a suit has at most about 21 items, so brute force is
  polynomial in theory (`n^21`) and useless in practice. What makes an exact answer cheap is that
  after pruning only a few hundred fits matter, and slot conflicts cut every branch hard.
- An **ILP** states it in a few lines: binary `x_f`; `Σ_{f ∋ s} x_f ≤ 1` per slot;
  `Σ_{f of i} x_f ≤ 1` per gear; a covering row per family; a weighted row per rating and set;
  armour as the objective. §6.8 explains why the search is still written by hand.

## 6. The solver

### 6.1 Fits from gear

For each gear on the wearer's world (`HoldingsStore::on_server`):
1. **Class**, from coverage (§2.4): cloak; underclothes, kept only with full coverage (shirt
   0x68 or pants 0x16); extremity clothing (option, off); outer clothing such as robes (option,
   off); armour; or, with no coverage, jewellery, aetheria (only the sigils the wearer unlocked)
   and weapons (option `hands`, off).
2. **Wearer filter.** Dropped with a reason: attuned and held by another character
   (Player_Inventory.cs:3278-3283); a wield requirement the wearer's sheet fails, each kind as ACE
   checks it (Player_Inventory.cs:2126-2228); heritage-specific armour of another heritage
   (Player_Inventory.cs:2084-2104); not appraised; coverage unknown. A gear whose *activation*
   fails (Arcane Lore, skill limit, heritage; WorldObject_Use.cs:204-228, 315-322) is kept for its
   armour, ratings and set, but its spells count for nothing.
3. **Shapes.** With coverage, the original plus the tailoring closure of §2.5, for loot-generated,
   unretained, non-society gear when tailoring is on. Without coverage, one fit per location bit.
   Fits touching a slot outside `A` are dropped.
4. **Values.** Family powers for the required categories, required ratings, set and weight,
   armour score, steps, gives.

There are 3 to 6 fits per gear, so a few thousand items give about 10-20 k fits, in microseconds.

### 6.2 Pruning

- **Nothing to add.** A gear that helps no requirement, has no armour and no set that grants a
  required category is dropped: it can never be needed.
- **Dominance with capacity.** Let `U(x)` be the union of the slots of all of gear x's fits. Gear
  x is dropped when at least `|U(x)|` other *kept* gears y each have every fit inside `U(x)` and,
  for every fit of x, a fit with a subset of its slots that is at least as good on every term:
  each required family's power, each required rating, the same relevant set at a weight at least
  as high (relevant: a set requirement names it, or one of its tiers grants a required category),
  armour score, steps and gives no worse. *Proof:* a suit's fits inside `U(x)` are disjoint, so
  at most `|U(x)|` of them are used, x among them; some dominating y is unused, and x's fit can be
  swapped for y's matching one with no new conflict, every requirement still met and no loss.
  Counting only kept dominators, in a fixed order, makes identical gear keep exactly `|U(x)|`
  copies: 300 identical "Minor Strength" rings become 2.
- **Bitsets.** Fits are renumbered `0..m`. For each slot, `on_slot[s]` is the bitset of fits
  using `s`. For each gear, `same_gear[i]` holds its fits. A node keeps `dead`, the fits now
  impossible; choosing f sets `dead |= ∪_{s ∈ occ(f)} on_slot[s] | same_gear[gear(f)]`.

### 6.3 The search: include or exclude

A depth-first search. Its state is the used slots, `dead`, the chosen fits, the ratings and set
counts reached and the armour, steps and gives so far.

1. **Prune.** Every unmet requirement must still be reachable: a family needs a live fit that
   carries it, or a set that grants it at a count the set can still reach; a rating or set count
   needs its optimistic total (6.4) at least its minimum. If one is not, back up.
2. **Branch.** Take the unmet requirement with the fewest live helpers (the fits that carry the
   family or the rating, or belong to the set or to a set that grants the family). Take its best
   helper h (most unmet requirements it helps, then armour). Branch twice: *include* h; then
   *exclude* h (mark it dead). The two branches split the suits between them, so nothing is seen
   twice and nothing is missed.
3. **Met.** When every requirement is met, go on to the armour fill (6.4) from this node.
4. **Bound.** The score's optimistic value (6.4) is compared with the incumbent (the k-th best
   when alternatives are asked for); a branch that cannot beat it is cut. Before the first suit is
   found nothing is cut on score, so the first answer comes as fast as feasibility allows.

### 6.4 Armour fill and the optimistic bounds

Once every requirement holds, the free allowed slots are filled for armour. Take the lowest free
slot with a live fit that has armour; branch over each such fit containing it, best armour first,
and finally over leaving the slot empty. Each leaf re-checks the requirements (a set's bonus at a
higher count is a different tier) and offers the suit to the incumbent list.

Bounds, each an upper bound because every chosen fit covers at least one free slot and no slot
is used twice:
- a rating or a set count: what the suit has plus, for each free slot, the most any live fit on
  that slot adds;
- armour: what the suit has plus, for each free outer slot, the highest armour level among the
  live fits on it.

### 6.5 No suit: the blocking requirements

When the search ends with no suit, the answer is a minimal blocking set, found by deletion. Start
with every requirement; for each in turn, drop it and ask again (a feasibility search that stops
at the first suit); if the rest still has no suit, leave it out for good, else keep it. What is
left cannot all be met together, and every member matters: drop any one and a suit exists. One
member alone reads "nothing can meet Legendary Strength"; several read "these cannot all be met
together". Each test is a search of its own, under the same budget.

### 6.6 Alternatives

The incumbent list holds the k best suits (default 5) that differ by at least one gear; a branch
is cut only against the k-th. The window shows each as changes against the first.

### 6.7 Running it

The search runs on its own thread with a snapshot of its inputs. It takes a cancel flag and a node
budget (default 5 million), and reports progress. A search stopped by its budget or Cancel says
so: "best found, not proven", or for no suit "none found, not proven impossible". A finished one
is "proven best" or "proven impossible". It never runs on the frame thread.

### 6.8 Cost estimates (to be measured, §10)

| stage | size | cost |
|---|---|---|
| fits | n gear × 3-6 | ~20 k fits for 5000 items; < 10 ms |
| pruning | per slot-union group, pairwise dominance | leaves m ≈ 100-600 fits (estimate) |
| node | bitset updates over `m/64` words per slot touched | ~0.1-1 µs |
| search | worst `O(2^depth)` include/exclude, depth ≤ live helpers | estimate 10^3-10^6 nodes for 20 requirements |

The worst case is exponential; the budget and the "not proven" mark handle it.

### 6.9 An ILP crate or a hand-written search?

Written by hand. The model is tiny after pruning. The capable solvers are C or C++ (HiGHS, CBC)
and would add a native build to CI and to a disk that is already tight; the pure-Rust ones
(`microlp` through `good_lp`) are basic at branching. A hand-written search also gives what the
window needs: progress, cancel, k-best, exclusion reasons, the blocking set and a deterministic
tie order. The tests check it against a brute-force oracle, not against a solver.

## 7. Where it lives

| part | where | depends on |
|---|---|---|
| the solver: pure, no server, no DAT, no I/O | new crate `crates/ac-suit` | nothing in the workspace: spell and set facts are passed in, the slot bits are its own |
| the facts: coverage, spell ids, ratings, set, activation limits, retained, the wearer's sheet | `ac-world` (`WorldObject.coverage`), `ac-loot` (`ItemStats`), `ac-client` (`HoldingRecord`, `CharacterHoldings.sheet`) | - |
| the adapters: holdings and sheet to `ac_suit::Gear` and `Wearer`; the spell table to `SpellFacts` | `crates/ac-client/src/holdings.rs` | ac-suit, ac-formats |
| the window | `crates/ac-plugin/src/panels/suit_builder.rs`, opened from the Items window | ac-suit, ac-client |
| saved briefs | the panel's `Settings` (`load`/`save`) | - |

Modules of `ac-suit` (leaf names new in the workspace):

| module | holds |
|---|---|
| `lib.rs` | the public types: `Brief`, `SpellGoal`, `RatingGoal`, `SetGoal`, `Requirement`, `Gear`, `Wearer`, `SpellFacts`, `SuitAnswer`, `Suit`, `SuitPiece` |
| `slots.rs` | `Slots(u64)`, the bit layout, player-facing groups, coverage classes |
| `cut.rs` | the three reduction tools (`Cut`) and their closure |
| `fits.rs` | gear to fits, the wearer filter and the exclusion reasons |
| `prune.rs` | dominance with capacity, renumbering, bitsets |
| `search.rs` | the include/exclude search, the fill, the bounds, the incumbent list, the budget |
| `blocking.rs` | the deletion filter for "no suit" |

Sketch of the API (names follow the root `CLAUDE.md`; `Request`, `Want`, `Item`, `Piece`,
`Outcome` and `Options` already exist, so they are not used):

```rust
pub struct Brief { pub spells: Vec<SpellGoal>, pub ratings: Vec<RatingGoal>, pub sets: Vec<SetGoal>,
                   pub allowed: Slots, pub choices: Choices }
pub struct SpellGoal { pub category: u32, pub power: u32 }
pub struct RatingGoal { pub rating: Rating, pub min: i32 }
pub struct SetGoal { pub set: u32, pub count: u32 }
pub fn build_suits(gear: &[Gear], wearer: &Wearer, facts: &SpellFacts, brief: &Brief,
                   stop: &AtomicBool) -> SuitAnswer;
pub struct SuitAnswer { pub suits: Vec<Suit>, pub proven: bool, pub nodes: u64,
                        pub blocking: Vec<Requirement>, pub excluded: Vec<(usize, Excluded)> }
pub struct Suit { pub pieces: Vec<SuitPiece>, pub ratings: Vec<(Rating, i32)>,
                  pub sets: Vec<(u32, u32)>, pub armor: u32, pub steps: u32, pub gives: u32 }
pub struct SuitPiece { pub gear: usize, pub slots: Slots, pub cuts: Vec<Cut>, pub brings: Vec<Requirement> }
```

## 8. The window

- **Brief** (left):
  - The wearer: a character on this world, online or not.
  - Spells: a search over the categories that item spells use, each with a tier picker showing the
    category's powers as tier names; a category the player can also self-buff warns that a
    stronger self-buff replaces it (§2.6).
  - Ratings: a minimum for each wanted rating.
  - Sets: a set by name with a minimum count.
  - Allowed slots: a paper-doll grid of the 21 slots, an upper bound.
  - Choices: tailoring, extremity clothing, robes, hands, sources (the wearer only / every
    character / mules too), the number of alternatives.
  - Build and Cancel, and a progress line ("812 k nodes, proven best" or "best found").
- **Result** (right):
  - A suit: a table of slot(s) | gear | held by (character, pack or worn, mule mark, snapshot age)
    | tailoring ("Armor Lower Reduction Tool: lower legs") | requirements it brings | other spells
    | ratings | AL | set; under it, every requirement with what meets it, rating and set totals,
    and armour.
  - No suit: the blocking requirements, and for each the gear that could have met it and why it
    could not (excluded, or no room beside the others).
  - Alternatives as tabs, each shown as changes against the first suit.
- **Footer**: tools needed against tools held (§2.5); gives needed, with "Deliver from mules" for
  pieces on mules (the existing `mules::DELIVER_KEY`, as the Items window does) and a list of the
  rest; "Copy as text"; a folded **Not considered** list by reason, with Refresh
  (`holdings::REQUEST_TOPIC`).

The builder never tailors, gives or equips by itself (§11).

## 9. Build steps (each its own commit)

1. This design.
2. `crates/ac-suit` with the modules of §7 and the tests of §10 (`-p ac-suit` only); the root
   `CLAUDE.md` crate table gains its row.
3. The facts: `WorldObject.coverage` from the WeenieDesc; `ItemStats` and `HoldingRecord` gain
   `coverage`, `spell_ids`, `ratings`, `set_id`, `set_weight`, activation limits and `retained`,
   all `serde(default)`; `CharacterHoldings.sheet`; the adapters into `ac-suit` and the spell
   facts from the spell table, with a data test that cantrip families resolve.
4. The `suit_builder` window, the Items window button and the menu entry.

All four are built (2026-11-20). Where v1 is narrower than this design:
- **Levelling sets** count pieces: every gear's set weight is 1. ACE counts summed item levels
  for a set with an `ItemXpStyle` (WorldObject_Set.cs:165-168); the snapshot does not carry the
  item level yet.
- **The spell picker** offers the categories cantrips and set bonuses give the wearer, each with
  every strength in it. Self-buff categories (§2.6) are not offered, so the warning of §11, item 8
  has nothing to warn about.
- **Progress** while searching is a spinner and the seconds spent; the node count and "proven"
  arrive with the answer.
- **Sets** are named by id and the first spell of their top tier ("set 19 (Master Brute's
  Strength)"); ACE's set names are not in the data the client reads.

## 10. Test plan

Hand-made instances in `ac-suit` (no data). Each has a known optimal suit or a known blocking set.
A = Strength (261), B = Endurance, C = Coordination, all at Legendary power unless stated.

| # | instance | expected |
|---|---|---|
| T1 | one ring with A; A wanted | the ring on the left finger (lower bit first) |
| T2 | rings with Minor A (5) and Epic A (25); Major A (15) wanted | the Epic ring; the Minor ring is not needed |
| T3 | only Epic A exists; Legendary A wanted | no suit, blocking: A |
| T4 | **tailoring needed**: leggings L (abdomen, upper and lower legs, loot-generated, AL 600, A); girth G (abdomen, AL 500, B); tassets T (upper legs, AL 400); A and B wanted | G on abdomen, L cut to lower legs by the Lower tool (1 step), T on upper legs; armour 1500 |
| T5 | same with tailoring off | no suit, blocking: A and B together |
| T6 | **a coat never becomes sleeves**: coat (chest and arms, A); breastplate (chest, B); A and B wanted | no suit, blocking A and B; no fit puts the coat on the arms |
| T7 | **a single-slot piece moves**: loot pauldrons P (upper arms, A); quest pauldrons Q (upper arms, no workmanship, B) | Q on upper arms, P cut to lower arms by the Lower tool |
| T8 | underclothes conflict: kimono top (0x78, A); full pants (0x16, B); necklace (B) | kimono and necklace; kimono and pants never together |
| T9 | two finger slots: rings with A, B and C, a bracelet with C | rings A and B, the bracelet on a wrist |
| T10 | one gear, one use: leggings with damage rating 3; damage rating ≥ 6 | no suit (never two cuts of one gear); ≥ 3 gives the leggings once |
| T11 | wearer filter: a level-180 piece for a level-150 wearer; a piece whose Arcane Lore difficulty is above the wearer's | the first excluded ("wield"); the second worn for armour, its spells meeting nothing |
| T12 | an attuned piece with A on a mule, and one on the wearer | only the wearer's |
| T13 | cloth gloves with A, extremity clothing off, then on | no suit, then the gloves |
| T14 | **full coverage**: a tunic (0x28) with A, a shirt (0x68) with A, breeches (0x13) with B, pants (0x16) with B | the shirt and the pants; tunic and breeches excluded ("partial coverage") |
| T15 | **rating minimum**: shirts and pants with damage rating 1-3, a cloak with 2; damage ≥ 6 | a suit summing ≥ 6, the most armour among them; ≥ 9 with only 7 available: no suit, blocking the rating |
| T16 | **set count**: four Summoner pieces in different slots, three Hearty; Summoner ≥ 4 and Hearty ≥ 3 | all seven; Summoner ≥ 5: no suit, blocking the Summoner count |
| T17 | **set spells cover a family**: a set whose 3-piece tier grants A; three set pieces, no gear with A | the three pieces; with only two: no suit, blocking A |
| T18 | **any subset of slots**: a lone ring meets everything, every slot allowed | the ring alone is a suit; fills add only armour |
| T19 | **impossible request**: A wanted, nothing carries it, plus satisfiable B | no suit, blocking exactly A (B is not named) |
| T20 | **oracle**: random instances (≤ 8 gear, ≤ 6 slots, ≤ 4 requirements, §2.3 shapes, random tools) | `build_suits` agrees with exhaustive enumeration on "is there a suit" and on the best armour, with pruning on and off |
| T21 | the tailoring closure | one row per shape of §2.3 |
| T22 | scale (`#[ignore]`, timed): 3000 synthetic gears with §2.3's shape frequencies, 12 requirements | finishes; nodes and time printed |

In `ac-client`, a data test (`#[ignore = "needs AC_DATA_DIR"]`): Minor to Legendary Strength share
category 261 at 5/15/25/35, and Blood Thirst and Spirit Thirst share 323.

## 11. Decisions

The first draft's open questions, settled by the user's answers (§1.1) and the recommendations
they approved:

1. Extremity clothing is out by default, an option, with ACE's steel rule in its tooltip.
2. Underclothes are allowed, never forced, and only with full coverage (§2.4).
3. Weapons and shield: option `hands`, off by default.
4. Aetheria: the sigils the wearer has unlocked.
5. Every requirement is hard; among suits, the most armour, then fewest tailoring steps, then
   fewest gives.
6. Item-self spells (Impenetrability, banes) are out of v1.
7. Set counts are requirements, and set bonus spells count toward families.
8. A family the player can also self-buff is allowed, with a warning in the picker.
9. Sources: every character on this world, mules included; the wearer's own gear wins ties;
   attuned gear held by others is out; snapshots older than a day are marked.
10. The builder gathers from mules through the existing delivery and lists the other gives; it
    never tailors or equips, since a cut is permanent.
11. `Skill` wield requirements are judged against the last-seen buffed skill and marked "needs
    buffs"; `RawSkill` against the base (Player_Inventory.cs:2133-2146).
12. Cuts are suggested whether or not the tools are held; the footer shows needed against held.
