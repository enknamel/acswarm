# The intent tree

What every character in a process is committed to, decided from the top down. Agreed with the
user 2026-11-23; replaces scoring every STEPS row against every other each tick with nothing
saying what the character is for. No flip detectors and no minimum dwell times: the game ends an
intent (done, a refusal, `NoWay`, a death) or the user changes it.

## Shape

One process holds one tree. Every node works the same way at every level: an intent and a stage,
from which it assigns its children their intents.

```
Process
├─ Escort job group "J"          stage: gather / work / fetch / park / halt
│   ├─ Escorts team               (one escort now; several later, the group splitting duties)
│   └─ Squad team                 (members A-H)
├─ Hunt group "area Y"            characters, or teams of characters
└─ …

Mule pool (outside the tree; any intent's town run borrows from it)
├─ Salvage shelf -> mules
├─ Keys shelf    -> mules
├─ Armor shelf   -> mules
├─ Weapons shelf -> mules
└─ Other shelf   -> mules
```

- **Decisions flow down, facts flow up.** A character reports its position, health, done,
  refused, dead, stuck; only its parent decides what follows. Siblings never read each other to
  work out their own part (the two-fellowships and gather-spot bugs came from that).
- **One parent per character at a time.** Moving a character between teams is its group's call.
- **A character's intent is a short list of stages.** Each stage lists the STEPS rows allowed to
  act, and the step taken when none does: always a step of the same intent, never another
  intent's row (an escort at the source no longer falls through to `grow`).
- **The intent owns the journey.** A buff or dodge tick no longer puts a walk down
  (docs/movement-plan.md first).
- **Interruptions return.** A death (recall, regroup) or a town run is pushed on top of the
  intent and, once done, the intent resumes at its stage. Which needs may interrupt which intent
  is one table.
- **Mules are a pool**, organised by shelf: an item goes to its shelf's mule by the server's item
  type, never its name; a full shelf takes the next free mule. Mules already loaded keep what they
  hold.
- **The standard hunt group** hunts an area together and loots as corpses come free, each corpse
  dealt to one looter; a corpse is opened again only for an item a particular character takes
  (a salvager's salvage, a quest want, a key for the lockpicker).
- **Threads only as needed.** The tree is plain data, decided once a tick; characters moving to
  threads later put that one object behind a lock.

## How we know it works

`walk_trial` runs the whole client offline at 20 Hz. Each scenario sets an intent and asserts it
makes progress (the squad reaches the errand, the job is handed in), never which rows ran, so a
loop between any number of states fails it.

## Steps, each on main with a test that fails without it

Built 2026-11-23/24: steps 1-5.
- Steps 1-3: paths logged; docs/squad-design.md section 12's tables gate the rows and the group's
  decisions; a journey under a duty is the intent's.
- Step 2, completed 2026-11-29 (the user: "a central controller that tells the agents what their
  goals are"): the squad's goals are assigned by the escort's job. Each tick it gives every member
  an `Assignment` (`team/assign.rs`: Gather, Stand, Hold, Follow, Hover over the job's one errand,
  Errand down to its own), said on his board word (`SquadWord::assigned`). A member does its
  assignment and nothing else for the job, reporting only what it needs (errand, body, buffs),
  which the job reads to decide; with none heard on a job it holds where it is. No member picks
  a destination from its own errand (Squad A did, on a tick he cleared nothing, and its gem
  carried it into the Facility Hub's void).
- Step 4, interruptions: escort and squad as section 12.4 (a death goes back and the squad holds;
  no town run on a job, one between jobs); a quest's town run only when it cannot go on (as
  before, `grow_town_run`); a hunt, anything.
- Step 4, the mule pool by shelf (`Shelf`, `mule_shelf_wanted`, `ac_plugin::mules::pick`). The
  keys shelf holds every legendary key, by wcid (`LEGENDARY_KEYS`); other keys stay with their carrier.
- Step 5, the hunt group deals corpses: the leader's plan deals each body to one hand its duty lets
  loot (`Mate.kept_off_bodies`) and names the bodies it left undealt (`Plan.undealt`), which nobody
  opens before its next deal; a shut body is opened again only for what was left for someone
  (`Shut.left_for`, as before). With no fresh plan the turns still decide.

1. **Paths derived and logged, no behaviour change** (`Client::intent_path`, telemetry `intent`,
   `tools/telemetry.py --intent`). Derived per character from today's roles and stages.
2. **The escort job group decides**: one gather spot, one fellowship founder, when the errand is
   dangerous; members are assigned "hover", "follow", "do the errand". The Escort and Squad stage
   tables gate the rows; the scattered escort guards go, one commit each.
3. **The intent owns the journey.**
4. **Interruptions** (death regroup, town run) and **the mule pool by shelf.**
5. **The hunt group deals corpses**, taking over from each character's own turns.
6. **Quest, Hunt and Follow intents** retire their `is_led`-style guards the same way.

## Open, for the user

- The Escort and Squad stage tables (rows allowed, idle step), written into
  docs/squad-design.md from the approved section 9-11 rules, new cells marked.
- Which needs interrupt which intent. Proposed: escort and squad, a death always and a town run
  only when parked; a quest, a town run only when it cannot go on; a hunt, anything.
- Which intent wins when several apply. Proposed: team role, then quest, then hunt.
