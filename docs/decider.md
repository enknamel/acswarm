# The decider

What a character does each tick is decided in one place. The user asked for this many times
("a central controller that tells the agents what their goals are"; 2026-11-30: "build it,
completely"). It replaces the scored STEPS table, the duty lists and the guards each row kept
about every other row.

## Why

Rows that each decided for themselves clobbered each other, and every fix added another guard.
On 2026-11-30 alone:
- **A row claimed every tick without getting anywhere.** The escort row walked to the Park stone
  and the town run never got a tick.
- **Two waits waited on each other.** The journey waited on a buff, and the buff waited on the
  counter.
- **A fact only one row kept fresh.** Supplies were counted only by the town run row, so on a job
  nothing saw the tapers run out.
- **A job limit every row had to remember.** The fight kept to 5 m of the errand and the loot
  did not.

## Shape

Each tick, after the housekeeping:

1. **Facts** (`autoplay/decide/facts.rs`): one pass works out what every decision reads. That
   covers the character, its fight, its bodies, its supplies, its run, its journey, its job and
   squad, and a counter at hand. No row owns a fact, and none goes stale because its row did not
   run.
2. **Decide** (`autoplay/decide/mod.rs`): `decide(&Facts) -> Plan` is a pure function. A test
   can run it with no client, clock or server. The `Plan` holds:
   - `tasks`: the rows to try this tick, in order. The reflexes come first, then the intent's
     stage table, then its idle task. A row not listed never runs.
   - `limits`: what the stage allows anywhere. This covers where he may step (a leash), what he
     may fight, which bodies he may open, whether he may cast (a counter at hand), and whether the
     road walks past fights.
   - `buff_first`: whether a journey waits for a buff. It is decided once, and never when nothing
     can be cast here.
   - `why`: the line the log and telemetry show.
3. **Do**: the rows run as executors, in the plan's order, and the first that acts has the tick.
   A row never asks another row's state to decide whether it may act; the plan already said so.
   The pickers (target, corpse, step) and the journey read `limits` and nothing else.

## Rules

- **Interrupts are one table** (`interrupts`): death, an urgent supply, a full pack and a dying
  body, against each intent and stage, as docs/squad-design.md 12.4 sets out.
- **A wait names what it waits on.** The decider gives a wait only when what it waits on can
  happen now, so two waits can never hold each other. No timers and no flip detectors.
- **A new rule is a row in a table or a field in `Facts` or `Limits`**, tested at `decide`, and a
  whole-tick scenario from the live state shows the character makes progress.
- **The intent tree** (docs/intent-tree.md) names the intent; the stage tables
  (docs/squad-design.md section 12) are `decide`'s tables.

## Built (2026-11-30)

- The tick perceives, gathers its facts and plans; `steps::weigh`, the `worth_*` scorers and
  `weigh_duties` are gone, and telemetry carries the plan.
- `perceive`: tags and salvage bags (were the salvage row's), the party's mode (the town run's and
  grow's), the buy list's shortfall (the town run's), and the walks a follower or escort lets go.
- `allowed` holds the stand-aside rules of explore, keep to the area, grow, resume the journey,
  read scrolls, salvage, give, summon, the buff top-ups, catch up and follow; `run_rank` the town
  run's fight and journey holds. Those rows no longer read another row's state.
- `limits`: the errand leash, the counter's hold on casts (a journey's buffs too), what may be
  fought (an escort's road, standing, errand; a follower's leader radius).
- The escort row no longer moves the job's stage (Halt is the job step's), and an escort standing
  for one behind never tells the squad he fights (the two waited on each other).
- One list of the bodies to open (`corpses_to_open`), read by the decider and the loot chooser
  alike: on the road a sought body planned the loot and the chooser opened another.

- The town run's own holds (the waits between runs, no slot for the money, a quest under way,
  the party's mode, the mule first) are `run_wanted`, asked as the facts are gathered: a run is
  planned only when one would start, and the row only carries it out (`run_as_wanted`).
- A recovery from a death decides its step as the facts are gathered (`recovery_step`); its
  buffs and the emptying of its body are the plan's buffs and loot rows, which hold every other
  goal (`RecoveryNeed`), and a buff down on the walk back puts the urgent pass ahead of it.
