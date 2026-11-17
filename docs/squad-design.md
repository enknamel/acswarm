# Squad design: eight characters raised to 50 under an escort

Goal: eight new characters ("the squad") reach level 50 fast. Then they and Blargerton make one
fellowship of nine. Blargerton is the escort until then: he buffs the squad and takes it through
quests it could not do alone. The squad is also sworn into one allegiance, so its members feed
each other XP. This is a design only. Every new autoplay rule in it waits on the decisions at the
end.

## 1. The server's rules this rests on

Cited from ACE, read-only (`reference/ext/ACE/Source/ACE.Server`).

| Rule | Where |
|---|---|
| A fellowship holds at most 9 members. | Entity/Fellowship.cs:26 |
| XP is shared evenly if every member is at or above `fellowship_even_share_level` (50), or within 5 levels of the leader. Within 6-10 levels it is shared by level. Beyond 10 levels nothing is shared. | Fellowship.cs:451-492, Managers/PropertyManager.cs:624 |
| With even sharing, each member gets 35% of every kill at 8 members (×2.8 in all). | Fellowship.cs:525-537, 604-626 |
| Quest XP is split flat, whatever the levels (`fellow_quest_bonus` is false by default). | Fellowship.cs:509-520, PropertyManager.cs:556 |
| Kill XP goes to each damager by its share of the damage. | WorldObjects/Creature_Death.cs:167-200 |
| A kill-task count goes to every damager who has the task, and to that damager's fellows in range. A fellow counts only if the damager has the task too (`fellow_kt_killer`, true by default). | Creature_Death.cs:209-300, PropertyManager.cs:554 |
| A monster corpse may be looted by its killer, or by a fellow of the killer when loot sharing is on. After the first open-and-close by anyone allowed, or half the 180 s rot, it is open to all. | WorldObjects/Corpse.cs:152-197, 200-233 |
| Beneficial spells may be cast on any player. There is no level gate. | WorldObjects/Player_Magic.cs:427-470 |
| Fellowship XP keeps the allegiance flag, so every fellow's share passes up its own allegiance. | WorldObjects/Player_Xp.cs:53-80, Fellowship.cs:507 |
| Level-proportional quest XP passes up the allegiance, not the fellowship. | Player_Xp.cs:441-455 |
| Passup: Generated% = 50 + 22.5·(Loyalty/291)·2 and Received% = 50 + 22.5·(Leadership/291)·(1+V), where V = 0.25 per *direct* vassal, at most 1. Sworn time is always counted as maxed. Grand passup uses 16/8 and comes to a few percent. | Managers/AllegianceManager.cs:200-316, Entity/AllegianceNode.cs:27 |
| No passup ever flows on a link whose patron was below the vassal's level at the swear. The level check on swearing itself is commented out. | WorldObjects/Player_Allegiance.cs:105, 342-346 |
| An untrained Loyalty or Leadership is 0 plus buffs. A skill buff counts even untrained. | WorldObjects/Entity/CreatureSkill.cs:154-192 |

Correction to the passup figure: at Loyalty and Leadership 0, passup is 25%. At 100 effective
skill in each it is about 39% for a patron with one vassal. 90% needs both near 291 and four or
more vassals. Plan on 25-40% for the squad.

## 2. The Sword of Bellenesse, checked

- **Hand-in.** The sword (32832) can be handed to any of three NPCs. Bhravarn ibn Salizim
  (7D64001D) gives a Replica Sword. Turien Di Furza (32D9003A) and Lucari di Bellenesse
  (27EC0016) each give a shield. Every one of them awards 1.15 of a level (cap 79M), shared with
  the allegiance, once per 72000 s per character, with no flag needed (quests.csv).
- **The sword itself.** It is Attuned and Bonded (int 114 = 1, int 33 = 1), so it cannot be given.
  Each member must loot its own from a corpse.
- **The source.** It drops 100% from the Escaped Thief (32833): level 115, 125,000 XP. One stands
  at load, and about 12 an hour come while it is killed (quest_sources.csv), so roughly one sword
  every 5 minutes.
- **How to get in.** Nothing in ace_world teleports into landblock 0x40D8: no portal destination,
  emote teleport, spell position, or spawned, summoned or event portal (portals.csv and the rest).
  0x40D8 is an outdoor landblock. Its one building (DAT 0x40D8FFFE, at local 132,60, with 391
  cells beneath it) is a walk-in cave, so there is no portal level limit to stop a lowbie.
- **The danger.** The cave is a high-level crawl: Bane Grievvers (115) at z -19, Ripper Grievvers
  (135) at z -25 to -43, Abhorrent Eaters (115) beside the thief at z -43.6, an Inferno (100), and
  "Mag-Ma!" lava hotspots at z -61.6. A lowbie touched by any of these dies.
- **What it's worth.** About 1.15 levels a day per member, if 8 kills (about 40 min plus
  clearing) are made every 20 h. Reaching 50 that way alone would take about 43 days. It is a
  daily bonus, not the engine.

The data has 702 level-proportional quest paths open below level 50, many worth 1.3-1.8 levels
each on a 20 h timer (forge essences, Zaikhal medallions, the 1.33 kill tasks). Choosing among
them from data (section 5) is where escorting pays. Fellowship hunting with escort buffs is the
engine.

## 3. Roles

Today a fleet entry's `Role` is Leader, Follower or Manual (crates/ac-plugin/src/lib.rs:73). The
team leader is the first by name of those asking to lead (ac-plugin/src/team.rs:175). The team's
fellowship rule recruits every teammate with no level check (ac-client autoplay/team/fellowship.rs),
so Blargerton on the squad's team today would end all sharing.

Add **`Role::Escort`**:
- It is heard on the roster like any mate (`Mate::role` already travels), so the squad knows
  where it is and what it is doing.
- It is never chosen leader, never recruited, and never founds a fellowship. The fellowship and
  leader code filter it out, which is one test each.
- It doesn't fight the squad's hunt targets. Kill XP goes by damage (Creature_Death.cs:167-200),
  so every point it deals is XP the squad loses. Whether it may step in to save a member is
  decision 3.
- It buffs the squad (section 4) and runs escort jobs (section 5).

One bus then carries one squad plus its escort, with no team names needed. Several squads would
need a party name on `Mate`, which is out of scope until asked for.

At 50 the escort becomes a Follower (or Leader) and the team rules found the nine-member
fellowship as usual. The switch is decision 2.

## 4. Escort buffs

- **The list.** The squad's buff list is the escort's own creature and life list, cast as the
  *Other* spells on each member, plus item spells on what each member wields. Each spell goes
  through `can_cast_well` (cast only what lands) and the vital sliders like a self-buff.
- **Knowing what is up.** The client sees only its own enchantments. So each member publishes
  its enchantments (spell id → seconds left) on its `Mate`. The escort reads the truth there
  rather than keeping a record of its own casts, and a dispel or death shows up at once.
- **Never lapse.** A spell is renewed before it ends on every member, with the same lead time the
  self-buff rule uses. Fights don't wait for it.
- **Order.** The member with the shortest time left goes first, and protections before skills.
  The escort stays within spell range of the squad, the way followers keep to a leader.
- **Cost.** 8 members × the list is a lot of mana and components. The components come from the
  loot profile's buy list (town runs as now). The escort's own mana and stamina rules decide when
  it rests.
- **What the squad gains.** Buffed skills are current skills, so the hunting-ground picker
  (`Ground::worth`, `best_ground`) already ranks harder grounds once the buffs are up. No
  new rule is needed for "hunt higher while buffed".

## 5. Escort jobs, chosen from data

An escort job is a pursued quest worked for the squad. The escort works the *source*, and each
member works its own hand-in. This uses the pursuit machinery as it stands
(autoplay/growth/pursuit, `fastest`, party looting by `Mate.quest_wants`).

**Candidates.** Every quests.csv row with XP (`xp`, or `xp_level` through `Quest::xp_at`) that is
open at the members' levels and off its `repeat` timer in each member's quest log, and whose want
comes from a quest_sources.csv source that:
- the escort can do by the game's rules: its own fight judgement on the creature;
- the squad cannot do alone, by the same judgement for the members.

**Rank.** Score = Σ over members `xp_at(to_next(level))` ÷ escort seconds, where escort seconds are:
- the journey there (`fastest`'s estimate);
- the kills needed (one per member for a drop at 100%, else ÷ chance) × 3600 / the source's per-hour rate;
- the hand-in journey.

The best job runs when the escort is free and the timers allow. Otherwise the squad hunts
under buffs. The Sword of Bellenesse falls out of this ranking; it is not hard-coded.

**By source kind:**
- **Attuned drop** (the sword). The escort kills, opens the corpse, takes nothing and closes it.
  That makes the corpse open to all (Corpse.cs:200-233). The member whose `quest_wants` holds the
  item loots it, one member per corpse.
- **Drop that can be given.** The escort loots it and hands it to the member who wants it, as the
  quartermaster hands over today.
- **Kill task.** The escort's damage only counts for itself. The member with the task must land
  at least one damaging hit (Creature_Death.cs:250-300); the fellows in range get the count only
  through a damager who has the task. A lowbie's spell must actually land on a level-115 creature,
  which `can_cast_well` may refuse. Tasks the squad can't tag are not candidates.
- **Talk, use or flag.** The escort clears the way, and the squad follows.

**Safety.** The squad waits somewhere quiet (a spot the escort has cleared, or outside the cave)
while the escort clears the way. It comes in on the escort's word along the cleared route, then
leaves again. A member's death costs vitae and a lifestone trip. That cost goes in the escort
seconds as a measured death rate, and a job that keeps killing members drops out of the ranking.

## 6. The allegiance

- **Shape: a chain**, A ← B ← C ← … ← H. For equal earners, total passup is the same for any
  shape with the same number of in-squad links (7). What differs is who gets it.
  - In a chain, seven members get +25% of one vassal's XP and only H gets none. H earns 0.8 of
    the others, which at level 50 is about 3 levels behind, inside the 5-level even-share band.
  - In fealty's binary tree, four leaves get nothing and the root gets twice as much. At 50 the
    leaves are about 5-6 levels behind, which breaks even sharing just before the goal.
- **Fellowship leader: a member mid-chain** (D or E). Even sharing is judged against the leader,
  so the leader should sit at the squad's median level.
- **When to swear: all at level 1**, straight out of the Academy, before anyone outlevels a
  patron. An equal level passes (Player_Allegiance.cs:105). A link sworn the wrong way round
  never passes anything up until it is re-sworn.
- **Loyalty and Leadership.** Training them at creation costs skill credits the squad would
  rather spend on magic or weapons. Buffs from the escort reach 25% → about 39% untrained
  (CreatureSkill.cs:154-192), so recommend buffs without training.
- **Blargerton.** Sworn as A's patron, he takes A's passup and the squad loses nothing. Blargerton
  swearing *to* the squad gives nothing (Player_Allegiance.cs:105). If he already serves a
  patron, A joins that allegiance.
- **Reuse.** The fealty plugin (ac-plugin/src/fealty.rs) already makes accounts and characters,
  waits for them to leave the Academy, and swears them. It gains a `Chain` shape beside its
  rank tree. The roster stays in owner-only `fealty.json`.

## 7. Phases

Each phase is gated as usual and merged on its own.

1. **Squad of 8 made and fellowed.** This uses only the fleet panel and today's team rules, with
   no new rule. Check live: 8 sessions in, one fellowship, even sharing (a kill's XP split shows
   in each member's telemetry).
2. **The chain.** Fealty's `Chain` shape. Test: a unit test of the swear order. Check on local
   ACE with scn accounts: every link shows in the allegiance panel, and a vassal's kill raises its
   patron's allegiance XP.
3. **Escort role.** Never leader, never recruited, doesn't fight the squad's targets. Tests in
   team/fellowship and team.rs. Check on local ACE: Blargerton-like god character plus 3 squad
   accounts; the fellowship stays without him and sharing holds.
4. **Escort buffs.** Enchantments on `Mate`, plus the other-cast list. Test: offline buff list over
   a roster of mates with expiries. Check on local ACE: no member's buff lapses for an hour of
   hunting (telemetry per member).
5. **Escort jobs.** Ranking from data, then the attuned-drop flow. Tests: ranking over quests.csv
   rows. Corpse opened and closed, then looted by the wanting member, run offline at the thief's
   cell. Check on local ACE first: 3 members, one sword each, handed in at Bhravarn. Live after.
6. **The switch at 50.** By hand or automatic, per decision 2.

## 8. What the server may change

Coldeve's settings can differ from ACE's defaults, and the client cannot read them:
- **Connections.** `MaximumAllowedSessionsPerIPAddress` (ACE.Common/NetworkSettings.cs:40, -1 =
  unlimited) and any multibox policy. Nine sessions from one address may be against the rules or
  refused.
- **Accounts.** `AllowAutoAccountCreation` (ACE.Common/AccountDefaults.cs:22). Fealty makes
  accounts by logging in. If Coldeve makes accounts on a website, the 8 accounts are made by hand.
- **Properties.** `xp_modifier`, `quest_xp_modifier`, `fellowship_even_share_level`,
  `fellow_kt_killer`, `fellow_quest_bonus` and `permit_corpse_all`. `xp_modifier` can be
  measured: Blargerton's XP for a kill against the creature's XpOverride. The rest are asked of
  the server's staff or watched in phase 1.

## 9. Decisions for the user

1. **The squad's make-up.** Recommend 8 war mages: autoplay's fight choice is built for casters,
   and buffs from one escort serve one kind best. Alternatives: a mix (melee and archers need
   item buffs and their own weapon rules), or your own list.
2. **Escort to fellow at 50.** Recommend you switch Blargerton's role by hand once all 8 are 50.
   Alternative: an automatic rule switches it when every member is 50 or over.
3. **Escort fighting the squad's targets.** Recommend never, except to save a member below the
   health slider (a heal first, then a kill), since every point he deals is squad XP lost.
   Alternatives: never at all; or freely, trading XP for speed.
4. **Escort jobs.** Recommend ranked from data (section 5), with only attuned-drop and givable-drop
   quests in phase 5 and kill tasks later. Alternatives: the Sword of Bellenesse alone first; or a
   list you pick in the quest panel.
5. **Allegiance shape.** Recommend a chain sworn at level 1, with Blargerton as the top member's
   patron. Alternatives: fealty's tree (more rank, uneven XP); or the chain without Blargerton.
6. **Loyalty and Leadership.** Recommend untrained, raised by the escort's buffs. Alternative: train
   both at creation (more passup, fewer credits for magic).
7. **Where the squad waits during a job.** Recommend at the cleared spot nearest the source,
   entering on the escort's word. Alternative: they stay outside the dungeon and come only for
   the loot.
8. **Coldeve's rules.** Recommend you confirm the multibox and account rules with the server's
   staff before phase 1. Alternative: phases 2-5 are built and checked on local ACE first, and
   live waits on that answer.
