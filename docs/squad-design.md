# Squad design: eight characters raised to 50 under an escort

Goal: eight new characters ("the squad") reach level 50 fast. Then they and Blargerton make one
fellowship of nine. Until then Blargerton is the escort. **He does all the killing; the squad
levels on quest XP alone.** Everyone stays together with him for every job. The squad is sworn
into one allegiance chain under him.

## 1. What the user decided

1. **The squad is a template**, configurable: 8 All-School Mages by default (Endurance, Focus and
   Self 100; Creature, Item, Life and War Magic and Summoning trained: all 52 credits).
2. **The switch at 50 is by hand.** Blargerton's role goes from escort to leader.
3. **Blargerton does all the killing.** That includes bosses, such as the Escaped Thief for the
   Sword of Bellenesse. The squad fights nothing.
4. **Escort jobs are easy quests** a level 1 can finish with him: an item his kills drop, an item
   picked up in the open world, or one he can simply hand over. They are chosen from data.
5. **The allegiance is a chain** with Blargerton at the top.
6. **No Loyalty or Leadership** is trained.
7. **The squad stays with Blargerton** for the whole job: to the boss, through every respawn until
   each member has its item, and on to the hand-in; an item one already holds is handed in first. He clears ahead of them and keeps them safe.
8. **Coldeve allows unlimited accounts.**
9. **Blargerton opens and closes every corpse** that holds something a member's quest wants. He
   leaves those items on it, and each member loots its own.

## 2. The server's rules this rests on

Cited from ACE, read-only (`reference/ext/ACE/Source/ACE.Server`).

| Rule | Where |
|---|---|
| Kill XP goes to each damager by its share of the damage, so the squad gets none of his kills. | WorldObjects/Creature_Death.cs:167-200 |
| A fellowship holds at most 9. XP is shared evenly if all are at or above 50, or within 5 levels of the leader. Within 6-10 levels it is shared by level. Beyond 10 levels nothing is shared. | Entity/Fellowship.cs:26, 451-492; Managers/PropertyManager.cs:624 |
| A kill-task count needs the squad's own damage (or a fellow's who has the task), so kill tasks are out. | Creature_Death.cs:209-300; PropertyManager.cs:554 |
| A monster corpse may be looted by its killer. After any allowed open and close, anyone may. | WorldObjects/Corpse.cs:152-197, 207-233 |
| How quest XP is paid: `AwardXP` is shared with the fellowship and the allegiance. `AwardNoShareXP` is shared with nobody. `AwardLevelProportionalXP` (`xp_level`, clamped by `xp_min`/`xp_max`) is shared with the allegiance only. | WorldObjects/Managers/EmoteManager.cs:126-177; WorldObjects/Player_Xp.cs:441-455 |
| Fellowship quest XP is split flat across the fellows, but only while the fellowship shares XP at all. | Fellowship.cs:508-520; Player_Xp.cs:53-68 |
| Passup: Generated% = 50 + 22.5·(Loyalty/291)·2 and Received% = 50 + 22.5·(Leadership/291)·(1+V). With nothing trained that is 25% of the vassal's XP. It flows from any XP shared with the allegiance. | Managers/AllegianceManager.cs:200-316; Player_Xp.cs:74-77, 122-128 |
| A link whose patron was below the vassal's level at the swear passes nothing, from the vassal or through it, until the patron levels up to the vassal's level. | WorldObjects/Player_Allegiance.cs:105; Managers/AllegianceManager.cs:262; Entity/AllegianceNode.cs:107-121 |

## 3. The road to 50 on quests alone

**Method.** The script reads quests.csv and quest_sources.csv; the XP table is from the DAT
(0x0E000018: 55,919,623 XP to reach 50). A quest is kept if all of these hold:
- It is an item hand-in or a talk path.
- Its level band opens by 50.
- It needs no flag, and no condition the data marks unreadable.
- Its giver stands somewhere a level 1 can reach.
- Its item comes from one of these:
  - a drop from a creature of at most level 150, for the estimate only (his own fight judgement
    decides live);
  - a floor pickup;
  - an unlocked chest;
  - an NPC.
  None of them may be event-gated, and each must be reachable.

**Reachable** means outdoors, a walk-in building (DAT LandblockInfo with buildings), or a dungeon
with a portal whose level band admits the member and asks no flag.

**Escort time.** Each job is costed at 20 minutes of travel and hand-in. On top of that, 8 items
each take one respawn at the source's rate (quest_sources.csv), or 10 minutes for a floor item
whose respawn is unknown. Each day the best XP per minute goes first, and a 20 h timer counts as
one solve a day.

**Days to 50 for each member** (the squad's levels move together, passup left out):

| What counts | 4 h of escort a day | 8 h a day | 16 h a day |
|---|---|---|---|
| Every row the data allows, the 100M+ fixed awards included | 1 day | 1 day | 1 day |
| Fixed XP at most 5M, level-scaled XP with its floor | 2 days (L45, then L54) | 1 day (L53) | 1 day (L61) |
| Level-scaled XP alone, no floor (worst case) | 8 days (~6.5 levels a day) | 5 days (~11 a day) | 4 days (~16 a day) |

The engine is a handful of awards worth millions. The Zaikhal medallions alone are 28.5M XP, which
takes a level 1 to 43 in one day. The Sword of Bellenesse, at 1.15 of a level per 20 h, is a small
bonus late on.

**The top quests** (XP at levels 1 / 10 / 30; the data's rows):

| Quest | XP at 1 / 10 / 30 | Repeat | Shared with | How it is had | Giver |
|---|---|---|---|---|---|
| Defense of Zaikhal, Gold medallion | 12M / 12M / 12M | 20 h | allegiance | drop: Gold Legion Castellan, L135 | Jun Sawashima, 49B6000D |
| Defense of Zaikhal, Silver medallion | 10M / 10M / 10M | 20 h | allegiance | drop: Silver Legion Castellan, L115 | Jun Sawashima |
| Defense of Zaikhal, Copper medallion | 6.5M / 6.5M / 6.5M | 20 h | allegiance | drop: Copper Legion Castellan, L100 | Jun Sawashima |
| Insignia Badge | 4.5M flat | 20 h | none | floor, 00330145 | Mancanza the Wanderer, 27EC001A |
| A Note from a Scout | 4.15M flat | 20 h | all | NPC: Scout Luzumin Abigwei | Royal Guard, BC9F0000 |
| Note from a Scout | 1.2M flat | 20 h | all | floor, 574F0101 and others | Royal Guard |
| Olthoi Hunting 6 / 2 | 850k / 750k flat | 20 h | all | drop: Olthoi Worker L50, Gardener L30 | Behdo Yii, 17B20122 |
| Lord Marsan's Log Book | 1.0 of a level | 20 h | allegiance | floor | Lieutenant Allandal, 4AB50019 |
| Sword of Bellenesse | 1.15 of a level | 20 h | allegiance | drop: Escaped Thief L115, cave 0x40D8 | Bhravarn ibn Salizim, 7D64001D |
| *Radiant Mana Infusion* | *275M flat* | *20 h* | *all* | *floor, C4F2012A* | *Lilly of Glenden Wood* |
| *Retrieved Void Crystal* | *100M flat* | *20 h* | *all* | *drop: Master Malsivir L125, dungeon 0x0044* | *Balior* |
| *Tamian's note / Storage Box* | *35M / 20M flat* | *20 h* | *none / all* | *floor* | *Astara Duskshield / Kaytin* |

The italic rows are end-game awards. The hand-in emotes checked so far have no condition at all:
Lilly's Radiant Mana Infusion, the Gem of Knowledge, Tamian's note and Kaytin's box. Any one of
these is past 50 in a single hand-in. But the data cannot see conditions on the item's pickup or
on its source, so the plan does not rest on them.

**How sure this is.** These are the data's rows, not tested runs. Every row in the table is to be
proven first on the local ACE with a fresh level 1: pick the item up or loot it, hand it in, and
read the XP. Then the plan is re-ranked. Further limits:
- Floor respawn times are unknown, so 10 minutes is assumed.
- Whether a 120 war mage kills a level-135 Castellan is his own fight judgement's call.
- The Castellans may be spawned only during the Defense of Zaikhal event. No event is in the data,
  but this needs checking.

**Proven on local ACE (phase 3, 2026-11-20).** A fresh level 1 per row handed the item in; the
XP is what it received. The Tamian note and the Log Book came from their real floor spots; the rest
were `@create`d (their drops are in the data). Every timer is 72000 s (ace_world `quest`).

| Quest (`Team.jobs` id) | XP at level 1 | Shared with | Timer stamped at | Who may do it |
|---|---|---|---|---|
| Radiant Mana Infusion (`give:40090`) | 275,000,000 | all | pickup | one in the party picking 700 (its Reinforced Door) |
| Tamian's note (`gottamiannote4award`) | 35,000,000 (to level 45) | none | hand-in | anyone; Champion of the Blood (L160) ground |
| Tamian's journal (`gottamianjournalaward`) | 23,400,000 | none | hand-in | each holding spokewithdelton (Tian Li Quan gives it only then) |
| Storage Box (`give:42111`) | 20,000,000 | all | pickup | anyone; L135-300 ground |
| Gold medallion (`goldknightmedallion`) | 12,000,000 | allegiance | pickup and hand-in | level 80 up (Gold Ward) |
| Silver medallion (`silverknightmedallion`) | 10,000,000 | allegiance | pickup and hand-in | level 65 up (Silver Ward) |
| Copper medallion (`copperknightmedallion`) | 6,500,000 | allegiance | pickup and hand-in | level 50 up (Copper Ward) |
| Insignia Badge (`give:31725`) | 4,500,000 | none | pickup | each holding icyhideout (the Icy Hideout's part of 0x0033) |
| A Note from a Scout (`give:24259`) | 4,153,202 | all | pickup | level 30 up (the Deeper Catacombs before Scout Luzumin) |
| Olthoi Hunting 6 (`olthoihunting6`) | 850,000 | all | pickup | anyone; Olthoi Worker L50 |
| Olthoi Hunting 2 (`olthoihunting2`) | 750,000 | all | pickup | anyone; Olthoi Gardener L30 |
| Sword of Bellenesse (`give:32832:32769`) | 1,150 (1.15 levels' worth) | allegiance | pickup | anyone; Escaped Thief L115 |
| Lord Marsan's Log Book (`give:32847`) | 1,000 (one level's worth) | allegiance | pickup | anyone |

- **Re-ranked:** `Team.jobs` holds these rows in this order. Tamian's note and journal together
  (58.4M) take a level 1 past 50 in one day, without passup.
- **Who may do it** is what `can_reach` checks, by the game's rules; a job is taken only when it
  holds for every member:
  - every portal on the way to the source lets its level and flags by (`quest_chain::can_enter`);
  - an NPC that gives the item asks only flags it holds;
  - the data's gaps are listed: the medallion wards (weenies 29429/29432/29430, from Portal Gems),
    the Icy Hideout's flag, the Reinforced Door (picked at even odds or better by someone in the
    party: skill at its 700, SkillCheck.cs:7; trained only, Lock.cs:125-131).
  - A fresh squad has six open: Tamian's note, the Storage Box, both Olthoi pincers, the Sword and
    the Log Book.
- **The hand-ins check no timer.** Each row paid twice in a row with two `@create`d items (only the
  journal, mid-emote, refused one). The 20 h limit of a pickup row is its pickup stamp alone, which
  an `@create`d item skips (Player_Inventory.cs:1249-1262).
- `/myquests` is switched off on the local ACE, so the client never hears a pickup stamp there.

## 4. The squad's own XP-sharing fellowship

Asked for by the user on 2026-11-21: "The squad needs to form an xp sharing fellowship". This
replaces the earlier "no fellowship for the squad".

- **One fellowship per group** (the user, 2026-12-19: "why are these 2 different things. It
  should be 1"; "I should be able to specify who is in the fellowship. Escort may or may not be").
  Who is in it is the group's `fellows` list, set on its header in the fleet window (section 14).
- **A list set**: exactly those named, nine at most (`MaxFellows`, Fellowship.cs:26). With the
  escort on it he founds and asks the listed members, sharing or not; off it, the first listed
  member founds and asks only the listed, and the escort founds none.
- **No list (best XP share)**: XP is shared only while every fellow is within 10 levels of the
  founder, or all are 50+ (Fellowship.cs:451-492). The escort founds one with the members his XP
  is shared with (`leech_fellows`), on a job, parked or hiding alike, and names himself founder
  (`SquadWord::founder`); with none to share with, the squad's first member founds the squad's
  own. Nobody is named until every member's level is heard.
- **A change of founder**: the one who leads a fellowship it founded and is named no longer
  disbands it (`squad_rival`, `disband_leech`). A member is in one fellowship at a time.
- **A member founding** is the one its escort names (`is_squad_founder`), with
  share-XP asked (the founding's flag, Player_Fellowship.cs:19-28; Fellowship.cs:51-54). The rest
  accept the invitations (`autoplay_accept_invites`). A fellowship is closed: only its leader
  recruits (Fellowship.cs:65).
- **The team's own recruiting**, not a new path: the founder gathers from the team's housekeeping,
  autoplay on or off and parked alike, since catch up holds a parked member's tick.
- **The escort is never recruited.** In it he is its founder; he turns down every invitation
  always, and a member founding never asks him.
- **What it shares.** Fixed `AwardXP` is split flat across the fellows (Fellowship.cs:508-520).
  Level-scaled and no-share awards never touch the fellowship. Loot needs none: Blargerton's open
  and close lets the squad loot (Corpse.cs:207-233).

## 5. The allegiance chain

- **Shape:** Blargerton ← A ← B ← … ← H, sworn at level 1, before the first hand-in. A level 1
  outlevels its patron within the first job, and a link sworn after that passes nothing until the
  patron catches up (Player_Allegiance.cs:105, AllegianceNode.cs:107-121).
- **What passes up.** Quest XP shared with the allegiance passes up: the medallions, the Sword, and
  every `AwardXP` row. `AwardNoShareXP` rows such as the Insignia Badge do not.
- **Who gains.** Each member gets 25% of its vassal's quest XP, so 7 of the 8 gain. That is left
  out of section 3's numbers, so the real days are fewer. Blargerton gets 25% of A's XP.
- **Grand passup** is a few percent more each step up.
- **Reuse.** The fealty plugin gains a `Chain` shape beside its tree (phase 2). Make squad asks
  for it (`fealty::ask_chain`). Fealty swears a chain's oaths only: each member out of the Academy
  whose patron is out too, all at once (one vassal a patron). The fleet runs the sessions, and a
  chain member keeps the player's rules and its role (`fealty::hosted`).

## 6. The roles

Fleet roles (crates/ac-plugin/src/lib.rs) gain **Escort** and **Squad**. The team role
(`autoplay::Role`) gains **Escort**.

**Escort** (Blargerton):
- The team is on, it leads (`team.lead`), and fellowship is off. The earlier "never the leader"
  gives way to "everyone stays with Blargerton": the squad follows its lead.
- It founds no fellowship and turns down every invitation. The team's recruiter never asks it.
- It does all the killing: his own fights as now, bosses included.
- **It leaves what a mate's quest wants** on every body it opens. It opens his kills as it loots
  them, and its close lets the member in (Corpse.cs:207-233).

  This overrides the order in which `called_to` (autoplay/loot/judge.rs) reads the claims, and the
  escort's own take verdict in `corpse_for_us` (autoplay/loot/choose.rs). Both normally follow
  CLAUDE.md's "the loot profile decides". Now, for an escort only, an item that a squad member's
  `quest_wants` holds is left for the first such member by name. That holds even when the
  escort's always list, Quests section, or any Keep or Sell rule would take it (`meant_for`,
  `wanted_by_mate`). The shut tells that member the item is its own (`judge_shut`).

**Squad** (the 8):
- Team, follow, autoplay and fellowship are on; fight is off. Its fellowship is its own (section 4).
- Its XP is quests' alone, so it fights nothing.
- It loots its own quest items off the opened bodies and hands them in.
- It needs a loot profile that takes only its quest items (rule 7 below).

**Back at 50.** Leader or Follower brings back what the two roles turned off: the team role
Fighter, the escort's fellowship, and the follower's fighting.

**Making the squad.** `squad::Template` holds the count (8 by default, any number), template, heritage, sex and
town. The fleet panel's Make squad button makes it for the session being played:
- each member gets an account of its own, remembered in the login store with a generated password;
- each gets a fleet entry with role Squad that creates its character on first Start;
- the escort's own entry becomes Escort;
- Start all followers starts squad members too.

## 7. Staying together and safe: what the team rules give

| Asked for | What exists | Gap |
|---|---|---|
| Stay close behind him | Following keeps `follow_distance` (4 m), and catches up first past twice that (autoplay/team/follow.rs). It flies when he flies, and plans a journey after him through a portal. | It **waits outside** while he is in a dungeon in another landblock (follow.rs:155-157), so it does not go in after him (rule 3 closes this for an escort). |
| He clears ahead | He fights as leader, picking the nearest within his radius (`pick_target`). | Nothing makes him clear the route before the squad walks it. |
| He deals with what turns on them | His leader's plan reads each mate's `hit_by` to deal mates targets. | The squad has fight off, and his own pick does not put a creature on a member first. |
| Protections up | Self-buffs only. | Casting buffs on the squad is new (rule 4). |
| Heals | The Healer role heals the worst hurt (autoplay/team/mod.rs:60). | The Escort role does not heal the squad. |
| Holding while he clears | The leader's plan can hold the party where it is (team/orders.rs:313). | Nothing holds it for an escort job. |

## 8. Phases

1. **Roles and the squad template** (this branch): Escort, Squad, Make squad, and leaving quest
   items.
   - Tests: an escort founds no fellowship and turns down one; a squad's fellowship never asks its
     escort; an escort leaves what a mate's quest wants whatever its own rules say; the roles'
     config; making a squad.
   - Live check on local ACE (scn accounts): Make squad for a god character, Start all followers,
     8 created, following, none fighting, none in a fellowship.
2. **The chain:** fealty's `Chain` shape, sworn at level 1 before any hand-in. Check on local ACE
   that the allegiance panel shows the chain and a hand-in's passup reaches the patron.
3. **Prove the quests** on local ACE, each row of section 3 with a fresh level 1. Then re-rank.
4. **Escort jobs:**
   - The best proven quest is pursued for the squad (each member's `quest_wants`).
   - He goes to the source with the squad behind and kills through the respawns.
   - The members loot, then everyone goes to the giver.
   - Rules 1-3 and 5-8 below decide how; each is asked first.
5. **Buffs on the squad** (rule 4).

## 9. Rules (approved 2026-11-20)

The user approved all nine, with N = 20 m for rule 2. Between jobs (every member's 20 h timers
running), the squad waits at a town lifestone, logged in, while Blargerton hunts alone; then he
collects them for the next job. Since 2026-12-17, with a dungeon for his hunt, it hides in that
dungeon instead and shares his XP (section 13). Follow-up answers the same day reshaped rules 1, 2 and 8 (section
10): recovery, not timeouts; nothing fought on the road; jobs only when due for every member;
drops for the squad alone. Anything beyond these is asked first.

1. The escort kills whatever attacks a squad member before anything else. *Built, as reshaped:*
   on a job's road he fights nothing; at the source only the sought creatures and what is after
   the party, a member's attacker his next pick (`after_squad`), never dropping a fight in hand.
2. The escort stops and waits when a member falls more than 20 m behind. *Built:* the STEPS row
   "escort" (96, above town run and fight) holds his journey while one is past
   `plan::ESCORT_BEHIND`, on a job only, and once waiting until all are inside the follow
   distance's `follow_break` (10 m at 4 m: `squad_inner`). One that cannot come is recovered
   (section 10).
3. Followers go into a dungeon after the escort, instead of waiting outside (follow.rs:155-157).
   *Built:* `follow_into` takes the portal into his dungeon (`hunt::entrance`), the visit planning
   the way whole, as keep to the area does. Any other leader is still waited for outside.
4. The escort keeps the squad's protections up (Other buffs, never lapsing, cast only if they land,
   `can_cast_well`). *Built:* body armour and the seven resistances (the default set), each the
   strongest spell for another he casts well, by effect and power, never by name (level VII is
   named apart), from the team row, on a member within the spell's reach (the server's only limit)
   whose own word says less than `top_up_within` is left. The one he lets down to the errand first
   holds within that reach above it (`Assignment::Protect`, `protect_height`) till he has them up:
   from the hover, 80 m up, it is out of his reach (75 m at most), and unprotected it dies at once.
5. The escort heals the worst hurt member, as the Healer role does. *Built:* `Role::heals_mates`.
6. The squad holds at the last cleared spot while the escort clears ahead. *Built:* a follower of
   an escort that is fighting stands where it is, in both follow rows.
7. The squad uses a loot profile that takes only what its quests want. *Built:* `Profile::squad`
   ("Squad", the quest rule alone), shelved and set by the Squad role, which also clears the
   player's quests.
8. Escort jobs are chosen and pursued from the ranked list, with each member's 20 h timers read
   from its quest log. *Built (section 10):* `Team.jobs`, by default the rows phase 3 proved
   (section 3).
9. The chain is sworn by fealty's `Chain` shape as each member leaves the Academy, before its first
   hand-in. *Built:* the chain. The Squad role pursues nothing until a job is taken up, and a job
   is taken up only once sworn (`autoplay_take_job`); the escort starts none until all are. Sworn
   is this process's fealty roster's word, handed to each member (`roster_sworn`), with the
   server's as a second source: ACE says an allegiance only at an oath or when asked
   (Player_Allegiance.cs:134, GameActionAllegianceUpdateRequest.cs:19). The sworn squad shares XP
   in its own fellowship (section 4), at the user's request of 2026-11-21.

## 10. Escort jobs (built 2026-11-20, one job run live)

The user's words: the squad plays together always and completes every quest together, so its
timers stay aligned. Blargerton ignores what he passes and keeps their health up. The group
recovers its own; what it cannot, it brings home and leaves for a human.

**The board** (`Mate.squad`, `SquadWord`). Each member says its running quest timers, whether it
is sworn, its level, its working pursuit's place (`JobPlace`: the place, the creatures sought when
it is a hunt, and whether it is a hand-in), its enchantments with time left, and whether following
found no way to him. He says his job (`EscortJob`: quest, squad by name, stage).

**Stages** (`autoplay/team/escort.rs`, moved on every tick by `autoplay_escort_job`):

| stage | he | the squad |
|---|---|---|
| Park | goes to the lifestone he is bound to (the squad's own town); once they are there and all sworn (an oath is sent from beside the patron), hunts alone; with a dungeon for his hunt and all sworn, hunts alone at once and founds his XP fellowship (section 13) | stands at it; or hides past the bounds of the dungeon he hunts (section 13) |
| Gather | goes to where they are parked | follows him |
| Work | leads to each member's errand: a hunt while any still hunts, else a fetch while any still fetches, else the first member's hand-in by name; stands by there | does what he assigns it (`team/assign.rs`): hovers over his errand, or is sent down to it, its own (`Assignment::Errand`, `is_released`); calls on a giver only then |
| Fetch | goes back to the member that died (it rises at its lifestone) or is stuck: lost or waited for, it gained no metre on him in 5 s (`is_stuck`) | follows |
| Halt | goes to the lifestone he is bound to and stands; status and a warning name the member and why | stands at it |

- A job is the first of `Team.jobs` some members have done and others not (the rest finish it
  before anything new, user 2026-11-27), else the first whose timers run for no member; every
  member sworn, and its source one every member may reach (`can_reach`, section 3). Gather turns to Work once all are within
  20 m.
- Work ends when every member's timer for the quest runs and none has an errand left (each has
  handed in). A pickup stamp starts the timer before the hand-in; the member carrying the item is
  still Ready to hand it in. The next job due for
  all follows at once; with none, Park.
- Fetch turns back to Work once the member is alive and within 20 m.
- Halt comes when a member is gone from the board (logged off, process ended), no journey
  reaches the one to fetch, or a member's pursuit of the job (worked out since it was taken) has
  nothing that can go on: the status and a note name the member, the job and why. It stays
  until a human changes something (a restart clears it).
- Members take the job up as a pursuit once sworn, and let it go when it parks or halts. Their own
  pursuit finds the source, sought creatures, giver and hand-in, worked out while they follow him
  (`pursuit_leader`). He hands in nothing.
- While he leads (Work) and one is more than 20 m behind, he stands still until all are within
  10 m: a journey under way is put down and planned again once the squad is up. One on its way
  (closing on him) is waited for, never fetched.
- The parking stone is the lifestone he is bound to (the squad's own town), wherever he stands.
- The Escort and Squad roles turn the party restock off: a member's empty pack would hold the
  party in Restocking, and growth (the pursuit's row) steps aside while it restocks.
- Only quests with a timer belong in `Team.jobs`: one without never shows a member as done.

**Checked live** on local ACE, 2026-11-20 (+Scn Mage and two fresh war mages, roles from the
fleet's entries): both left the Academy, parked at the Holtburg lifestone, swore the chain
(Gamma to +Scn Mage, Delta to Gamma), and fought nothing and joined no fellowship. Not yet live:
a job (needs `Team.jobs` from phase 3), a hand-in's passup (ACE's `@grantxp` shares nothing).

**A whole job, live** on local ACE, 2026-11-20: escort Sqd Lead (level 5, fresh), Sqd Eta sworn to
him and Sqd Theta to Eta, the job Lord Marsan's Log Book (real floor pickup at 2A940016, hand-in to
Lieutenant Durgan in Fort Tethana). A throwaway admin, cloaked, kept `@smite all` going round the
escort and at the book: Shadow Nightmares there kill a level 5. Seen: Park at the Fort Tethana
stone, Gather, Work to the book (Eta had his from a try before, Theta waited for it to come
back), a lifestone recall to Durgan, both paid 6,783 XP, then Park again, the squad standing at
the stone while he hunted alone. Deaths on the way (before the admin's guard) were fetched and
the job went on.
- Passup, measured: Eta got 1,765 from Theta's 6,783 (26%), and Sqd Lead 1,812 (Eta's 26% and
  about 46 from Theta through Eta).
- Fixed on the way, each with a test:
  - a follower's pursuit was held "following", so no errand reached him;
  - the party restock held the members;
  - he led to Eta's hand-in while Theta's book had not come back;
  - he said "waiting" for the squad but walked on;
  - Theta's "no way" 250 m behind him: he had slid up a hillside too steep to stand (2A920008),
    and the planner's goal set took no node below such a goal (wayfind `ends`);
  - the first try parked at Qalaba'r, the town nearest the Academy's own coordinates.

**Not handled yet:** a member that loses the way again as soon as it is fetched loops between
Work and Fetch; Fetch's "no journey reaches the member" is the backstop (Halt).


## 11. A dangerous errand: cleared first, the squad out of reach (the user's rule, 2026-11-21)

Seen live: at A Note from Tamian Wilmot (`gottamiannote4award`, a floor pickup, 35,000,000 XP each)
Warlocks and Champions of the Blood killed two members while Blargerton only dodged and healed.
The user's rule: the squad flies out of the monsters' range but close by, Blargerton clears the
spot, then the squad flies in and loots.

- He clears a job's pickup or hand-in outdoors of what fights him or a member there: a monster
  the server has after him or a member (`WorldObject::pursuing`, `hover::is_on`), never one it
  has since walked home or put to rest, nor one he left alone, with no shot at it from the note
  (`is_left_alone`): safe enough, the Bloods respawn faster than he clears them (the user,
  2026-12-01); the member he sends down runs in till it has it, whatever turns on it, then
  goes back up (`Autoplay.running_in`); one idle about it does not count, however
  near (the user's choice, 2026-11-29, after Bloods respawning 19-24 m off the Tamian note held
  everyone up for 7 minutes; earlier, 2026-11-22 and 11-28, one idle within its VisualAwarenessRange
  held them up and one on him did not). While one fights us he says the errand he clears
  (`SquadWord::clearing`). There, as on every errand's landblock, rule 1 holds: his saved hunting
  area and his own pursuit do not narrow his fight.
- Farther off, the squad walks his route there with him, the party's one journey (the user,
  2026-12-01; docs/movement-plan.md), flown high where he flies; one whose escort is heard only on
  the board plans its own. A member within 100 m of it (flat, `HOVER_NEAR`) flies straight up,
  then hovers 80 m above it (`HOVER_ABOVE`). ACE notices a player within a creature's awareness,
  18 m by default and 75 m at most, measured in 3D (Monster_Awareness.cs:288, 377, 382).
  Hovering, it is not behind him (`SquadWord::hovering`).
- Once nothing fights us, one at a time each flies down to it, never dropped from the height, and is
  let go to its errand. Should one start on us, the rest wait above again.
- He stands on the errand and fights from it: no step past 5 m of it (3D, `ON_ERRAND`) for a shot,
  and a creature he cannot hit from there is left alone (the user's choice, 2026-11-29); what he
  fights stands within 40 m of it (`CLEAR_RADIUS`). Off it, knocked or fallen off its roof, he goes
  back by the planner's route, flown high (the user's rules, 2026-11-22 and 11-25), and lands on it.
- The job's road is flown high, out of reach (every one always may fly, the user 2026-12-01): his
  route, the squad on it. Still aloft when he moves on, a member closes on him in the air while he
  flies, and holds 80 m over him while he stands; it comes down only at a hop's mouth, or sent to its
  own errand once clear, one at a time (the user, 2026-12-02: never down to him while he fights).

## 12. Stage tables under the intent tree (approved 2026-11-23)

The escort job is a group (docs/intent-tree.md): it decides once for everyone and assigns each
character its part. Each part is a stage: the STEPS rows allowed to act, by worth as now, and the
step taken when none does. That step is always the stage's own, never another intent's row.

- **Every stage:** the reflexes (survive, dodge, leave trap, recover, academy, unlock, urgent
  buffs, vitals) and housekeeping run as now.
- **NEW** marks a cell that differs from today; the user approved every one on 2026-11-23 (a town
  run between jobs when needed). The rest write down today's behaviour under the approved rules
  (sections 9-11), now as one table instead of guards in other rows.

### 12.1 The group: what it decides, and what it assigns

| Group stage | Begins when | The escort is assigned | The squad is assigned | Ends when |
|---|---|---|---|---|
| Park | no job is part done, nor due for every member | go to the lifestone he is bound to, then hunt alone once all stand there sworn | stand at the stone | a job is part done or due for every member, all sworn: Gather |
| Park, hiding (section 13) | parked, all sworn, his hunting area or ground a dungeon every member may enter, `Team.while_hunting` = `HideAndLeech` | hunt alone at once; found his XP fellowship with the members it is shared with | hide: into the dungeon, then 80 m above its top, held there | as Park; the order also ends when he hunts open ground or the setting changes: stand at the stone |
| Gather | a job is due | go to where the squad stands | follow him, meeting him on the way; **NEW:** hover, if within 100 m of an errand with something to clear | all within 20 m of him, or hovering over the errand: Work |
| Work, on the road | Gather done, or an errand done with more left | lead to the next errand (`errand_of`) | follow | he stands on the errand's landblock |
| Work, clearing | something he would fight would notice the squad at the errand | clear it, flying back on if 40 m off | hover 80 m above it, within 100 m of it | nothing there would notice: at the errand |
| Work, at the errand | on its landblock, nothing to clear | stand by it; fight only what the job seeks or what is after the squad | do their errands: loot, pick up, hand in | every member has handed in: next job due, else Park |
| Fetch | a member dead or stuck | go back for it | follow him | it is alive and within 20 m: Work |
| Halt | a member gone from the board, unreachable, or its errand unable to go on | stand at the lifestone he is bound to | stand at it | a human changes something |

**NEW: the group decides these once for everyone.** Today each member works them out for itself
from the board.
1. Where to gather: where the squad stands, at the parked stone only with all of them at it (cc057eca).
   With creatures about that spot outdoors, the squad gathers 80 m above it, out of their reach, and
   he stands at the spot (the user's choice, 2026-11-28; `gathering_aloft`).
2. Who founds the squad's fellowship: the member whose name sorts first (ce7e13c1).
3. Whether the errand is dangerous. It then holds from Gather on, not only once Work reaches it.
   This is the cell that would have kept B, F and C up high on 2026-11-23.
4. Which errand comes next: `errand_of` (section 10).

### 12.2 The escort, by stage

| Stage | Rows allowed (plus the reflexes) | When none acts |
|---|---|---|
| Park, going to the stone | escort, team, buffs | walk to the stone |
| Park, hunting alone | every row, as a hunter alone | grow |
| Park, the squad hiding (section 13) | every row, as a hunter alone; his fellowship is seen to every tick (`is_fellowship_owed`) | grow |
| Gather | escort, team (heals and protections, rules 4-5), buffs | go to the squad |
| Work, on the road | escort, team, buffs; fight nothing (rule 1); **NEW:** no loot on the road ("ignores what he passes", section 10) | walk on along the route |
| Work, clearing | escort, fight (only what is on him or a member, section 11), summon as fight, loot (bodies within 5 m), team, buffs | fly back to the errand and stand on it |
| Work, at the errand | escort, fight (rule 1), summon as fight, loot (he opens bodies so the squad can loot, section 6), team, buffs | stand by the errand |
| Fetch | escort, team, buffs; fight nothing | go to the member |
| Halt | team, buffs | stand at the stone |
| Standing at his stage's place (the gather spot, the stone before the squad stands there sworn, the Halt stone) | escort, fight (only what attacks him: approved 2026-11-24, `is_escort_standing`), team, buffs; the squad holds not for this fight | stand there |

**NEW: never during a job (Gather, Work, Fetch)** (a supply at its urgent level parks the job
first, 12.4)**:** town run, mule, give, salvage, read scrolls,
grow, explore, keep to the area, follow, catch up, resume the journey (his journey is the
intent's: docs/movement-plan.md). Today a town run can win a tick mid-job: `worth_town_run` asks nothing about a job.

### 12.3 A squad member, by stage

Its role already turns fight and the party restock off (sections 6, 10).

| Stage | Rows allowed (plus the reflexes) | When none acts |
|---|---|---|
| Stand (Park, Halt) | team, buffs, read scrolls, town run between jobs if needed | stand at the stone |
| Hide (Park, section 13) | catch up, follow, team, buffs; no town run from hiding | in the dungeon: fly up out past its bounds, hold there; outside it: the stone, till he leads it in |
| Gather | catch up, follow, team, buffs | follow him; **NEW:** hover if the group says the errand is dangerous |
| Follow (Work on the road, Fetch) | catch up, follow, team, buffs; holds while he fights (rule 6) | follow him |
| Hover (Work, clearing) | team, buffs | hover 80 m above the errand |
| Do the errand (Work, at the errand) | loot (bodies he opened), grow (its pursuit's errand), town run (only the giver's hand-in or take-up call), team, buffs | stand by the errand |

**NEW: never during a job:** a town run to sell or restock, mule, give, salvage, explore, keep to
the area. Its pack holds only quest items (rule 7), so nothing should call for one. One that
somehow fills waits for Park.

### 12.4 Interruptions

| Need | The escort, on a job | The escort, parked | A squad member |
|---|---|---|---|
| Death | recover (a reflex), then go back to the squad; meanwhile the squad holds where it is (`Assignment::Hold`), hovering on if it hovers, until he is within 20 m of the member he comes back to (the first alive not hovering; the stage gathers the rest) | recover, hunt on | recover only once he has its body safe (the user, 2026-11-28): under an escort, job or not, it never goes back for a body alone; its body out is its errand (`JobPlace::corpse`), which he leads to before any other on Work, clears and lets it down to as any pickup (section 11); a supply at its urgent level parks the squad first, as for any job (12.4) |
| Pack full | **NEW:** no town run till Park | town run, mule first | **NEW:** no town run till Park |
| A supply on his buy list at its urgent level | the job parks and his town run goes first, from wherever he is (not first to the stone), the job taken up again after (the user, 2026-11-30: "restock between jobs and break off at urgent"); his own pursued quest does not hold it | town run first, no job taken up | - |

**Room to loot (the user's rule, 2026-11-23).** He always has room to loot.
- **NEW:** a job is taken up only once his pack is not low. Parked, a town run comes first.
- **NEW:** full or not, he opens every body the squad may need, taking nothing himself. Today
  `room.laden` stops new bodies being opened, and the squad then cannot loot its quest items.

**Jobs the escort does for the squad (the user's direction, 2026-11-23; not built).** An escort
seldom loots for himself. A job's steps split into:
- those he can do for everyone: kill, open, carry a quest item that lets the job go on, unlock;
- those each member must do itself: use the portal, hand in, take the flag.

The user's example: on Aerlinthe Recall he does all the work, and the squad only steps into the
watcher's portal at the end. Each quest's split is worked out from `ac_world::quests` and proved
on local ACE before it joins `Team.jobs`.

### 12.5 Built (2026-11-23)

Each on main with a test that fails without it:
- `Client::duty` and `weigh_duties` (autoplay/intent.rs) gate the goal rows by these tables.
- A released member's town run is its giver's call only; standing between jobs it may run one.
- The errand ahead is judged dangerous from Gather on (`errand_ahead`); a member hovering over it
  counts as gathered.
- He opens bodies on a job whatever his room (`room_for_loot`); a job waits for room to loot
  through it (`has_room_for_job`): low with loot to sell, a town run, or a mule first. Low on
  keepers alone, no counter would help, and the job goes on.
- Dead on a job he goes back to the squad (`watch_own_death`), which holds where it is.
- He names the founder (`SquadWord::founder`); members found or give way by that one answer.
- Already the group's own: the gather spot (`JobStage::Gather`) and the next errand (`errand_of`).

## 13. Hidden in the dungeon he hunts, sharing his XP (the user's rule, 2026-12-17)

The user's words: "For escorting on a hunting ground, I want the squad to go to the dungeon, then
hide outside the dungeon bounds by flying. They should also be in an xp sharing fellowship with
the escort. Escort will be hunting normally, squad stays hidden in the dungeon leeching xp from
the escort."

**The setting.** `Team.while_hunting` on the escort (`SquadIdle`): `HideAndLeech` by default, or
`WaitInTown`. The autoplay panel shows it for the Escort role. It reaches the members as his
assignment on the board (`Assignment::Hide { cell }`, a landblock alone), given to each member
that is in the dungeon; one outside it stands at the stone (`Assignment::Stand`).

**When the order stands** (`watch_hide`, the escort's housekeeping, every tick). All of:
- his job stage is Park, or he is on a job of no quest's (a body, or leading one back in), and the
  setting is `HideAndLeech`. An oath or a level not heard yet (a login) lifts nothing;
- flying is allowed by his movement rules;
- he hunts a dungeon: his hunting area is a dungeon, else his ground is one entered by a portal
  (`hunted_dungeon`). With no ground chosen (dead, between grounds) the last order stands, so the
  squad is not walked to town and back; on open ground it ends;
- every member may enter it by the game's rules (`quest_chain::can_enter`: each portal's level
  band and flag) and a portal outdoors leads in. One kept out, none is sent;
- it is a dungeon's own landblock, flat with no terrain (`WorldGrid::is_dungeon_block`). A dungeon
  under a surface landblock is left out: flown up, a body would rise through the ground into an
  outdoor cell.

While it stands and every member is in the dungeon he is free to hunt alone (`is_squad_parked`).
Anything else leaves today's Park: the squad at the town lifestone.

**Never alone, never unbuffed** (the user's rule, 2026-12-19: "if they aren't safely parked
anymore, they must buff to travel"). A member outside the dungeon (a death, a recall, a first
login) says the dungeon's way in as its errand (`hide_errand`, `JobPlace.hide`). With every member
sworn that makes a job of no quest's (`park_or_gather`), the same as a body's: he gathers the ones
outside at the stone, puts his protections up on them (rule 4), leads them to the way in, and
stands on it clear while they hover out of reach above; each is let down in turn
(`member_let_down`) and takes the portal. Those already hidden stay hidden throughout and are
never counted behind. With all inside the job is done and he hunts on. Live before this, four
members dropped at the stone by a reconnect went to the Tusker Barracks door alone and died there.

**What a member does** (`hide_for_escort`, in the follow rows; duty `MemberFollowing`).
1. Outside the dungeon: the stone, then with him as above; let down at the way in, its portal
   (`follow_into`, the nearest by `hunt::entrance`).
2. Inside: flying on, straight up out through the ceiling, then across to the hide spot, and held
   there. Its cell stays the dungeon cell it left by (`Player::fly`).

**The hide spot** (`hide_spot`): over the middle of the dungeon's collision bounds
(`CollisionWorld::bounds`, every triangle of the block), 80 m above their top (`HIDE_PAST`). Every
room lies at or under the top, so the spot is 80 m or more, in 3D, from any place a creature
stands. Above, never below: a flight down sets down on each floor it meets.

**Why nothing notices it there.** ACE starts a monster on a player only within its visual
awareness, 18 m by default and 75 m at most (Monster_Awareness.cs:377, 382), measured in 3D
between the two bodies (:288).

**Why the XP is shared there.** For kill XP ACE gives a fellow nothing when one of the two is
indoors and the other outdoors, or both are indoors in different landblocks; else a full share
within 600 m on the flat (Fellowship.cs:639-668, `MaxDistance` :633). Indoors is the cell id the
client reports (0x100 up), which the member keeps.

**Who is in his fellowship** (`sharing_fellows`). Sharing is on only with every fellow at 50 or
above, him too, or every fellow within 10 levels of him (Fellowship.cs:453-492;
`fellowship_even_share_level`, PropertyManager.cs:624). He takes in the larger of those two sets,
eight at most with himself the ninth (`MaxFellows`, Fellowship.cs:26), the highest levels left
out. One in it that stops qualifying (levels gained) is dismissed. With nobody qualifying he
founds none and the squad keeps its own. The server sets no distance on recruiting
(Fellowship.cs:76-134), so members are asked on their way.

**Leaving.** A job due gathers the squad as before: with all of it flying, the gathering spot is
where he stands (`gather_spot`), in the dungeon, and each flies down to him. A town run or a death
of his changes nothing: the squad stays hidden. Told to stand at the stone, a member's journey out
is planned from the hide spot and flown to the dungeon's way out.

**Tested offline** with the game's data, autoplay and body at 20 Hz in dungeon 0x01F6: up to the
spot and held a minute in a cell of the dungeon; down to a gathering in it; to its Surface portal
when told to stand in town.

**Not yet checked on a live server.**
- Whether ACE keeps a body flown out through a dungeon's ceiling where the client says, or holds
  it at the wall (`update_object_server`, Player_Tick.cs:463-478). Outdoors the hover works live.
- Whether its creatures, 80 m under, stay idle in practice, and the XP share as read above.
- The fellowship hand-over both ways (his founded, the squad's disbanded, and back).
- A squad under level 50 with an escort more than 10 levels above gets no XP by ACE's rule: it
  hides and nobody is in his fellowship.

## 14. Groups: the whole squad set at once (the user's rule, 2026-12-18)

The user's words: "I need to be able to configure the whole squad at once not individually. So I
want to set squad to hide and leech, escort hunts", and "I want it set up at a top level view. I
may want to run many different squads and escorts. Or say 4 escorts with 5 leeches in a squad. Or
any mix. Or multiple squads with multiple escorts. Or a group of just hunters in a group."

**The file.** `groups.json` in the config directory (`ac_plugin::groups`, through ac-store): a
list of groups, each a name, its members by character name with a part (`Escort`, `Leech`,
`Hunter`), and one setting, `leeches` (`SquadIdle`: `HideAndLeech` or `WaitInTown`). It holds no
account and no password, and is kept apart from the fleet's roster and the login store. A
character is in at most one group: placed in one it leaves the other, and a file written by hand
is tidied as it is read (`Groups::tidy`: groups named apart, a character kept where first listed).

**In the fleet window** (`panels/fleet/grouping.rs`), the place the whole fleet is managed:
- The character table is drawn a section a group. A group's header row holds its name in a box
  (type over it to rename), how many of its members are playing, a note on its escorts, its
  `leeches` order and Remove. Its members follow, the leading escort first; one not playing is
  still shown, dimmed, "not playing". Characters in no group come last under "no group". With no
  groups at all the table is as it was.
- Every row keeps what it showed and gains two cells: Group (none, each group, "new group…") and
  Part. One pick moves a character; into a new group it is made and named "group N" at once. A
  character joining from none takes the part its fleet role is nearest to (escort, squad as
  leech, else hunter); moved between groups it keeps its part.
- The header's note: "no escort for its leeches" as a warning when a group has leeches and no
  escort; "NAME leads" for one escort; "N escorts: NAME leads, the others hunt" for several.
- The Sessions roster has the same Group and Part cells for each account with a named character,
  so a character is placed before it is ever started. The compact view shows the sections and
  headers to read; changes are made in the table.
- Each group has its own leader star and distance to leader (`rows`, by `Mate.group`).
- A grouped character's Follow box is disabled, "set by group NAME", and the Regroup button asks
  only the characters in no group: following in a group is its parts' (`free_rows`).

**Every session reads it.** The store plugin (`GroupStore`, headless too) seats each session's
character every tick (`Client::take_seat`). An edit in the window goes to it on the board
(`groups::ask_edit`), is written the same frame and seats the running sessions on their next
tick, no restart. It looks at the file once a second and reads it again when another process
wrote it. A file that will not parse is logged and the list in hand stands.

**Derivation** (`Seat::derive`). While seated, these team settings are the seat's and the
character's own wait under it (`Autoplay.seated`), given back on leaving every group:

| part | team | role | lead | follow | also |
|---|---|---|---|---|---|
| Escort | on | Escort | yes | no | `while_hunting` = the group's `leeches`; restocks alone |
| Leech | on | Fighter | no | yes | forms the fellowship; restocks alone |
| Hunter | on | Fighter | no | no | - |

A leech is what the fleet's squad role makes of the team settings; its fight, loot profile and
quests stay its own, as do every part's follow distance, fight radius, debuffs and jobs. A
setting something else changes under the seat (a fleet role, a script) becomes the character's
own. The Autoplay panel shows what the seat derives disabled, "set by group NAME". A character
in no group keeps its own settings.

**Groups do not mix.** A mate says its group on the board (`Mate.group`, empty in none), and one
place keeps only the reader's own: `TeamView::seen_by`. Leader, squad, fellowship recruiting, the
plan and the bodies dealt all read that view, so none crosses a group, in one process or over the
bus. The characters in no group are a team of their own, as before.

**One leader.** A group's escort whose name sorts first leads it (`Group::leader`, from the file
alone, online or not) and runs the stages and jobs of sections 10 to 13 unchanged. Any other
escort sits as a hunter. A hunter follows nobody: one following an escort is his squad
(`Client::squad`). A group of hunters alone is a party of equals on one board.

Not built: several escorts sharing one squad's duties (docs/intent-tree.md, the escorts team).

**Jobs.** A group's header has a jobs menu: the quests its escort takes the squad through before he
hunts, ticked from the default list (`escort::JOBS`), kept best first (`Group.jobs`: `None` his own
list, empty none). A job unticked while under way is put down at once
(`a_job_taken_off_the_list_is_put_down`); with none he only hunts and the leeches do as the group says.

**Fellowship.** Beside it is the fellowship menu: a tick per member, escort included, for who is
in the group's one fellowship (section 4), or "best XP share" for no list.
