# Bugs

Worked top down. Each entry says how it shows (a telemetry or log line, a `tools/scenarios.sh`
check) and is closed by a commit whose scenario run passes. Add new reports at the bottom of their
priority; a live report starts from the telemetry (`tools/telemetry.py`, `--marks` for F9 presses).

## 1. Stops the character playing

- **The same unreachable creature, again and again.** Scn Mage on the lower floor of the Mite
  Sentry building (0xBDAF0100) picked one Mite Sentry six times in four minutes, each time "getting
  Mite Sentry in sight" then "giving up: no damage in a while" after 20 s, with three roams from
  indoors cut short between and the ground's quiet minute waited out indoors (scenario idle2).
- **Wedged at the end of a long walk to a ground.** Scn Blade, 4.4 km on foot to hunt Banderling
  Guard, stood 81 s then 40 s at B2A10022 (34273.5 30958.9 90.0), 59 m and then 14 m from the goal,
  wedged 24/40 and 20/20 samples, no "no way" (scenario scn-town2).
- **A walk back that cannot close its last point loops.** Scn Seller in the ACB5 mine stood 390 s
  "back the way it came" 0.25 m from a trail point it never reached (RETRACE_ARRIVE 0.2); each
  stuck replan found no path and retraced to the same point (scenario scn-ghost; the mine itself is
  reachable now, but the loop is not bounded).
- **No walk out of the ACB5 mine to the open ground.** Scn Blade in 0xACB501C6 stood 77 s on a
  journey step "walk inside" to a point 63 m off outdoors, no route in the block and the steering
  straight at the mine's wall; replanning gave the same step (scn-duds, 18:35:14).
- **Wedged in the Facility Hub floor.** Scn Taper on a town run stood 75 s at 8A02015E (26552.4
  342.5 -6.0): placed at exactly -6.0 the body moves in no heading, from -5.5 it settles and walks
  (offline repro in the scenario 2026-11-01; same class as B2A10022 above).
- **No aim at a block edge on the coast.** Scn Bow on its way to a Black Rat ground stood 88 s at
  2CB50003 (8448.6 34823.9 0.0), on the 2B/2C block line, the steering answering no way to a goal
  24 m east; the body walks by hand. Travel's no-progress check takes about 40 s (10 s plus three
  replans) before it gives up a step the steering has no way along.
- **A creature on the floor above, in a dungeon.** Scn Bow in a Tusker dungeon (5C49013A) stood
  91 s "getting Female Tusker in sight", the Tusker 6 m up; dungeons' floors meet this more often
  than the open ground did (the "same unreachable creature" above).
- **Stepping out of a counter's building at Nanto.** Scn Mage, after Archmage Yuzai Zhen
  (E6320103), stood 124 s aimed straight at a point 120 m outdoors with no route out of the room.
- **Held 0.42 m from a corner waypoint.** A new character on a platform in 0xA9B2 (78.2 85.9 97.5)
  stood 124 s "getting Black Rabbit in sight", 0.42 m from its route's first waypoint: a corner is
  held until the body stands on it (`Route::target`, ON_THE_SPOT) and it could not. Offline over the
  same static geometry the walk arrives, so something the map lacks was in the way (scn-shots).
- **Popped 14 m up onto a spot the planner cannot leave.** Scn Mage on the way to an Essa Sclavus
  ground went from (23746.6 26317.9 157.9) to (23744.3 26326.2 172.3) in 0.4 s at 7B890029, then
  stood 85 s while every walk out was "Planner(Stranded)" and the journey replanned each second
  (scenarios 2026-11-09, c0557ba1). The body's collision lift, not the route.
- **The body runs up terrain too steep to stand (hillside follow).** At the one pace (run rate
  2.7) a follower's first leg to the foot of the hillside at 2A920008 runs straight over a 6 m
  hump: bare terrain is followed at any slope (stride.rs, "Bare terrain: followed"; FloorZ 0.66417,
  PhysicsGlobals.cs:50, is not applied to terrain), so the body climbs 2.8 m off the leg's floor,
  is off the corridor, finds no way from the slope and flies, ending 2.7 m below the leader:
  lost_leader. Fix: FloorZ from the terrain triangle stepped onto, the same in the graph and the
  body, a 5 cm margin at creases; the F985 four-block-corner trial is the regression to beat.
  Test: a_leader_on_a_hillside_too_steep_to_stand_is_followed_to_its_foot (ignored till then).
- **A grow journey that never moves (exploring_does_not_pace).** At the one pace the Holtburg
  Dungeon is walked round inside RESTART_EVERY; explore stands aside and grow sets off "going to
  hunt White Rat (step 1 of 7)" from (98, -169.9, -24) in 0x01F6: a walk in the slot, the body
  never moving, and explore stands aside while it travels. A stall at any pace. Test:
  exploring_does_not_pace_between_two_rooms (ignored till then).


## 2. Plays badly

- **Experience goes to weapon skills with no weapon to use them** (Scn Blade raised Heavy Weapons
  to 149 holding only the Academy's training bow). Found because the fixtures had no weapons; a
  character that has lost its weapon plays the same way.
- **Tapers counted as two needs** (Named and Component). Shows as: "short of Prismatic Taper, Lead
  Scarab, Prismatic Taper" in the status line.
- **The Academy tutorial fallback cannot finish for a bow soldier**: no damage to the Olthoi,
  then out of arrows.
- **A character with no recall walks kilometres for a supply.** A new war mage, short of Lead
  Scarab that no counter near Holtburg sells, set off at once for archmages 3.3 km off on foot
  ("Singud Trell the Archmage it is ... 3309 m by on foot"), 199 pyreals in hand, and spent 77% of
  the run in town or on the road (scn-final). "Town is one spell away" holds only with a recall.
- **The corpse choice flips each frame between two.** Scn Mage at ACB5 alternated "walking to
  Corpse of Small Fledgling Mukkir (19 m)" and "walking to Corpse of Drudge Slinker (13 m)" every
  tick for 2 s (scn-nav3, 15:25:00).
- **Explore never goes into some rooms.** A sweep of explore from every room of the Holtburg
  Dungeon had "no way into" 0x164, 0x154, 0x276, 0x1BE, 0x148 and 0x13C over 140 times each (and
  0x295/0x296, up a wall, as they should be): if a walk reaches them, their creatures are never
  found. Check each with `has_way_to` against a walk offline.
- **Our shots burst as they leave some spots.** +Scn Mage's Shock Wave and Frost Arc arrived
  stopped and hidden 1.2 m out (ACE's world-entry collision, SpellProjectile.cs:219) from spots in
  0x01F601FA, 0x01F60272 and 0x01F60231 with nothing in our collision within half a metre and no
  door near; two such casts now move the caster (`hear_burst`), but what the server strikes there
  is not known.
- **A "no clear shot" at a creature hitting us.** Blargerton stood 20 s "getting Drudge Servant in
  sight" while it hit him from 1.5 m (0x01F60230). The shot test itself was right 46 of 46 in
  those rooms (below), so the likely fault is where our world had the drudge: check whether a
  creature chasing us is left at its last reported spot. The shot is thrown now either way.
- **"On" a target in the shot notes means within 2 m of it**, which read 5 of 46 shots wrongly
  (four struck something in front of the target, one hit though landing 2.6 m off). Damage is
  the truth; a note should not call a shot a hit without it.
- **Our collision has a wall the server does not.** A new character's Lightning Bolt flew 44.3 m in
  0xABB4 through a wall our collision puts 28.1 m out (scn-shots, "shot:" notes): the shot test
  refuses shots the server would let through.

- **Scn Taper never casts again after its tapers come.** Fails "casting again" on 998e841d and
  c0557ba1 alike (2026-11-09): 13-15 km to Master Celdiseth for the tapers, then 2.5 km to a
  Merchant to sell loot, and the run is over before it is back at a fight.

## 3. Tooling

- **Four follow tests over `no_data()` depend on timing.**
  `the_status_line_of_a_follower_survives_the_tick_that_wrote_it`,
  `the_status_is_cleared_again_once_the_leader_is_reached`,
  `no_errand_of_its_own_is_started_while_the_player_plays` and
  `a_journey_put_aside_before_following_is_not_taken_up_after_a_stop` run over `no_data()`: the
  region build fails at once ("Planner(OutOfRegion)") unless the process-wide `REGIONS` or a slow
  builder thread answers first. Run alone they fail on main as far back as a4de872; in the full
  suite they mostly pass.

- **"wedged" counts only fully blocked steps.** A step the walls slide back to where it began
  reads as progress, so a body going nowhere for 12 min showed wedged false in every sample; the
  steering's own no-progress check (`STUCK_AFTER`) is what saw it.
- **`--create` with no template makes a crippled character** (60 attribute points, 18 HP at
  level 5); use a template, as `tools/scenarios.sh` does.

## Fixed

- **The nearest ground, however little it paid** (this merge): a level 35 went to five
  Armoredillos 2 km out. Grounds, dungeons among them, are ranked by XP per health point and how
  busy they are, and the best of six over a 20-minute stay, journey counted, is gone to.
- **Explored Mountain Keep on the way through it** (this merge): Blargerton, bound for the Tumerok
  Cave, was drawn into a fight in Mountain Keep; the explorer took the dungeon for the ground and
  went round three rooms out of reach every 7 s. A dungeon crossed on the way is not explored, the
  explorer starts over at most once a minute, and a portal inside a dungeon its graph has no way
  to is dropped from the journey.
- **480 s at a counter with no way up to it** (this merge): Scn Mage, 4 m from Archmage Asaina
  al-Arqis in Zaikhal (on main as well). A walk up past 20 s gives the counter up.
- **Healed for 0 forever under vitae** (this merge): with a 40% vitae penalty the client read his
  health as 116/194 while the server's max was 116, so he cast Heal Self I over and over and
  restored 0. Vital maximums now count vitae (after multipliers, before additives). Live after a
  restart: 116/116, rising as the penalty wore off.
- **Flipped between "closing on" and "getting in sight" of a creature below** (this merge):
  Blargerton on a hill at AD7D0013 at a Drudge Lurker 58 m off and 18 m under him, 1048 times in a
  minute. The spot to shoot from, found for the full reach, was kept after the reach was cut to 29 m
  for shots striking the slope; now it is looked for again. Offline from his spot: 24 m off with a
  clear shot in 2.5 s, where he had stood.
- **Vulnerabilities only on creatures over a health setting** (this merge): cast now when a kill
  would take more than two of the attack spell, by the damage his own hits of it read; the setting
  is the floor only until a spell of his has landed.
- **Stood in the Facility Hub on the way to the Tusker Barracks** (this merge): a portal's berth
  was tested on x and y alone, so the portals of the upper floor blanked out the corridors under
  them. It keeps to its own floor now; offline from his landing spot, at the Tusker Abode portal in 12 s.
- **Stuck upstairs at the Scrivener's** (this merge): the graph had the stair up and none down (the
  body walks down onto a ramp 0.33 m under the tread its node stands on), and a journey's points on
  a block line were walked at straight. Offline from Blargerton's spot: at Boddry's counter in 22 s,
  where he had stood; the dungeon explore sweep unchanged, 0 of 601 runs stalled bar the sealed rooms.
- **Hour-old corpses and creatures after a portal trip** (fbefc18): back in the Holtburg Dungeon,
  Blargerton asked corpses from earlier trips to open three times each, cast at a creature the
  server no longer had ("Target not acquired"), and let a Spikey Armoredillo hit him meanwhile.
  What was set aside on leaving now lapses after ACE's 25 s; live, a target left 40 s was described
  again by the server.
- **Stood on the portal re-using it** (fb7bef9): the stop of a server walk was never reported, so
  ACE judged the use from a position up to 250 ms short. Live, a portal used from 11 m: 0 of 5
  teleports before, 5 of 5 after.
- **The shot test, checked against the server** (this merge): +Scn Mage cast Frost Arc III at a
  Wood Target Drudge (stands still) from 46 spots round three places in Blargerton's rooms of the
  Holtburg Dungeon. Predicted clear: 23, all did damage; predicted blocked: 23, none did. Every
  shot note now says what the test predicted, and shots are watched with autoplay off too.

- **Stood 20 s beside a drudge "getting it in sight"** (this merge): Blargerton in 0x01F60230, the
  drudge 1.5 m north. Our shot test found no clear shot and no spot with one, and the fallback walk
  at the target was done already, so nothing moved until "no damage in a while"; his arcs from
  there were landing. With nowhere to walk the shot is now thrown and the server decides.

- **Cast at a drudge for 40 s and hit nothing** (this merge): Blargerton stood in 0x01F60230
  casting Frost Arc III every 3 s at a drudge 1.6 m off, no projectile flying, until a step of 2 m
  let one through. Our shot bursts as it leaves some spots; two bursts from one spot at an unhurt
  target now mark it for a minute, and the next cast is thrown from a clear spot elsewhere. Closed
  doors count in the shot test (the server flies a spell into a shut door it lets a walk through).
  Live on local ACE, +Scn Mage in the Holtburg Dungeon: casts that left 31% and 49% before, 87%
  after; longest run of casts that never left 40 (69 s) and 35 (59 s) before, 4 (9 s) after.
- **Explore stood still or paced** (this merge): an aim beside a corridor wall read as no way in and
  every room round the character was shut; an aim up a stair was drawn back onto the sill; a walked
  room on the way counted as arriving (0x21A/0x216 every 0.8 s). A sweep of 90 s of explore from
  every room of the Holtburg Dungeon: 55 of 319 runs stalled before, 0 of 601 after (bar a sealed
  group of rooms 12.8 m over the portal's room that nothing reaches).

- **A mine at ACB5 had no way in** (550b8d7): Mukkirs on a floor 17 m under the hill were fought
  from above, a corpse there waited on 36 s, a seller stood 390 s inside. The graph now leaves out
  overlay cells no portal leads into and joins indoor hops the body's own step walks; offline the
  walk goes down to the floor and back (a_mine_is_walked_down_to_its_floor).
- **Two town-run planners** (this merge): ac-vendor's whole-trip `errand::plan` was dead code, and
  the first stop and the next were chosen by different rules (and a 300 m reach). One rule now,
  `errands_for` through `choose_stop`, for every stop and the panel's button.
- **Autoplay's walk outlived autoplay; a ghost target cast at** (57ee6d4): see that commit.
- **Our spell taken for a fellow's arrow** (this merge): in a huddle, a fellow's arrow beside us was
  taken for our Frost Arc, its speed (24.9 against 40 m/s) feeding the arc aim; ours is now the one
  flying at the target.
- **Ran at a bookcase for 12 minutes** (759744a, e2890ea): Blargerton, squeezed between a row of
  bookcases and a chest 0.75 m apart in the Holtburg Dungeon (0x01F60233), was routed from the node
  nearest him, a lattice point snapped out to the bookcases' far side, on every replan. A route now
  starts at the nearest node a straight walk reaches. Offline on the real dungeon: still there
  after 30 s before; round the end of the bookcases to the corpse after. `find_path` cost unchanged
  (ACB5 185 -> 182 us, Holtburg 115 -> 117, the dungeon 985 -> 999). Scenarios: one run all passed;
  two had only the ACB5 ledge corpse (the entry above) over 30 s.
- **Never went to town when low on supplies** (95e6782, f372476): a due run waited 8 min after
  any run, waited out a walk to a ground as "busy", ranked under every fight (only the last step
  started one), stopped at 600 m for loot, and a component sized from a small taper line (two
  scarabs beside 100 tapers) was never urgent. Starting a run is now its own step over starting a
  fight; a supply run waits only after a futile one (a sale-only run keeps 8 min, or the fighters
  spent a third of their time selling), and buy lines ask the character's skills (kits need
  Healing). +Scn Taper, no tapers at the Mosswart ground, main -> branch: set off 20 s -> 0 s,
  tapers in the pack 150 -> 130 s. Scenarios (scn-town2 against idle2 on main): kills Mage 8 -> 14,
  Blade 12 -> 12, Bow 1 -> 6; in town 0-24% before, 0-23% after.
- **Standing about for no reason** (0d345d7): a crowded ground whose spot falls inside a building
  was camped from indoors for good (the new character, 134 s), and after a town run the quiet
  minute was waited out in a shop before any ground was chosen (four characters, 38-45 s). Idle
  20 s or more indoors, before -> after: Mage 42, Blade 45 -> 0, Bow 45 -> 0, Seller 38 -> 0, new
  character 164 -> 0 (scenarios idle1, idle2); the Mage's 93 s after is the entry above.

- **Stood in a pocket among props** (91c32c7): from where the body stood the graph found no path
  anywhere and the steering leaned on the prop for good (Mosswart ground 61 s, run E; the Academy
  spawn). The steering keeps a trail of where the body walked and, stuck with no path, walks back
  along it to where the graph finds a way on. Offline on the real map: before, 18.2 m short after
  30 s; after, at the goal in about 6 s.
- **Stood under a creature on a roof** (00e938b): an outdoor goal far above the terrain was
  dropped to it, so the walk to a Mite Sentry 4.3 m overhead ended beneath it; a goal on a floor
  now keeps its height and the path takes the ramp up. A spell or arrow with no clear shot walks to
  the nearest reachable place it clears from. Scn Taper's stall seconds 87 and 77 (runs F, J) -> 0
  (run K, where it reached the roof).

- **Walked into a pocket at the Academy spawn** (6556d76): a steering reset a tenth of a second
  into a routed walk to Jonathan aimed straight at him until the next line check, into a pocket
  among the props no path leaves. Before: stuck 53-55 s (runs A, B, D), 388 s and never out (E),
  the Jonathan shortcut never working. After: route kept, out by Jonathan at 5.9 s, no stall (F, G).

- **Stood in a shop aiming through its wall** (733ed66): the walk out of a building aimed at the
  threshold, within `ARRIVE` of a character just inside, so it ended at once and the next walk
  (112 m to Shopkeeper Renald) leaned on the wall; the block's graph finds no path that far from
  indoors. Now it walks out to a spot 5-10 m outside on the way it came in. Scn Mage: 241 s stalled
  in both runs before; 0 s after (run A: out of Boddry's shop in 2 s); data test replays Cindrue's.
- **A caster in hand and no attack spell: no fight at all** (35e30cf). Scn Blade held a looted
  Staff for whole runs, "no attack spells known" 2,397 times, 0 blows, with a Battle Axe in its
  pack. Now it takes up the axe: in hand from 2.6 s, 25 blows (187 points), 3 kills (run B).
- **A purchase refused in silence for three minutes** (e974d12): sized at 34 a taper where the
  server charges a stack as one item (150 at Magus Guthima's 1.55 cost 5,115 against 5,109), and
  the silent refusal asked again every tick. Silent refusals 1,203 and 1,212 -> 2 (the bow's arrow
  wield, not a buy); 677 tapers and a scarab bought at the first ask, then 32 casts (run C).

- **No way back to town from a far ground** (3b64241): the planner believed a leg on foot only to
  1200 m, so a ground reached through a one-way portal had no way home. Scn Taper, out of tapers
  2.5 km out: before, 17 "no way to" refusals; after, none, a 656 s walk planned, at Magus
  Guthima in 129 s. (Its purchase then failed: see the stack price below; "150 bought" in the
  first report counted asks, not arrivals.)
- **Standing about a quiet ground** (f37ffc3): longest idle 237 s -> 24-63 s.
