# Squad design: eight characters raised to 50 under an escort

Goal: eight new characters ("the squad") reach level 50 fast. Then they and Blargerton make one
fellowship of nine. Until then Blargerton is the escort. **He does all the killing; the squad
levels on quest XP alone.** Everyone stays together with him for every job. The squad is sworn
into one allegiance chain under him.

## 1. What the user decided

1. **The squad is a template**, configurable: 8 war mages by default, "like Blargerton".
2. **The switch at 50 is by hand.** Blargerton's role goes from escort to leader.
3. **Blargerton does all the killing.** That includes bosses, such as the Escaped Thief for the
   Sword of Bellenesse. The squad fights nothing.
4. **Escort jobs are easy quests** a level 1 can finish with him: an item his kills drop, an item
   picked up in the open world, or one he can simply hand over. They are chosen from data.
5. **The allegiance is a chain** with Blargerton at the top.
6. **No Loyalty or Leadership** is trained.
7. **The squad stays with Blargerton** for the whole job: to the boss, through every respawn until
   each member has its item, and on to the hand-in. He clears ahead of them and keeps them safe.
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
| No passup ever flows on a link whose patron was below the vassal's level at the swear. | WorldObjects/Player_Allegiance.cs:105 |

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

## 4. No fellowship for the squad

Kill XP is not what the squad earns, so a fellowship has nothing to share for them.
- **Fixed `AwardXP` is split** flat across the fellows (Fellowship.cs:508-520). That breaks even
  only when every member hands in every time, and it loses when one is away.
- **Level-scaled and no-share awards** never touch the fellowship.
- **Loot needs no fellowship.** Blargerton's open and close lets the squad loot (Corpse.cs:207-233).

So the squad hands in **outside any fellowship**, and the squad role turns fellowship off.

An aside that needs no rule: Blargerton *in* a fellowship with the squad would switch sharing off,
since they are 10+ levels apart (Player_Xp.cs:53-68). Each member's quest XP would then stay whole,
and fellow loot rights would come with it. That is the same result, so the plan keeps him out, as
decided.

## 5. The allegiance chain

- **Shape:** Blargerton ← A ← B ← … ← H, sworn at level 1, before the first hand-in. A level 1
  outlevels its patron within the first job, and a link sworn after that passes nothing
  (Player_Allegiance.cs:105).
- **What passes up.** Quest XP shared with the allegiance passes up: the medallions, the Sword, and
  every `AwardXP` row. `AwardNoShareXP` rows such as the Insignia Badge do not.
- **Who gains.** Each member gets 25% of its vassal's quest XP, so 7 of the 8 gain. That is left
  out of section 3's numbers, so the real days are fewer. Blargerton gets 25% of A's XP.
- **Grand passup** is a few percent more each step up.
- **Reuse.** The fealty plugin gains a `Chain` shape beside its tree (phase 2).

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
- Team, follow and autoplay are on. Fight and fellowship are off.
- Its XP is quests' alone, so it fights nothing.
- It loots its own quest items off the opened bodies and hands them in.
- It needs a loot profile that takes only its quest items (rule 7 below).

**Back at 50.** Leader or Follower brings back what the two roles turned off: the team role
Fighter, the fellowship, and the follower's fighting.

**Making the squad.** `squad::Template` holds the count (at most 8), template, heritage, sex and
town. The fleet panel's Make squad button makes it for the session being played:
- each member gets an account of its own, remembered in the login store with a generated password;
- each gets a fleet entry with role Squad that creates its character on first Start;
- the escort's own entry becomes Escort;
- Start all followers starts squad members too.

## 7. Staying together and safe: what the team rules give

| Asked for | What exists | Gap |
|---|---|---|
| Stay close behind him | Following keeps `follow_distance` (4 m), and catches up first past twice that (autoplay/team/follow.rs). It flies when he flies, and plans a journey after him through a portal. | It **waits outside** while he is in a dungeon in another landblock (follow.rs:155-157), so it does not go in after him. |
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

## 9. Rules for the user to approve (none built)

1. The escort kills whatever attacks a squad member before anything else.
2. The escort stops and waits when a member falls more than N m behind.
3. Followers go into a dungeon after the escort, instead of waiting outside (follow.rs:155-157).
4. The escort keeps the squad's protections up (Other buffs, never lapsing, cast only if they land).
5. The escort heals the worst hurt member, as the Healer role does.
6. The squad holds at the last cleared spot while the escort clears ahead (orders.rs:313).
7. The squad uses a loot profile that takes only what its quests want.
8. Escort jobs are chosen and pursued from the ranked list, with each member's 20 h timers read
   from its quest log.
9. The chain is sworn by fealty's `Chain` shape as each member leaves the Academy, before its first
   hand-in.
