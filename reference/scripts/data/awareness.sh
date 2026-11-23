#!/bin/sh
# Regenerate crates/ac-world/data/awareness.csv: each creature's VisualAwarenessRange
# (PropertyFloat 31), the metres within which it notices a player (ACE Monster_Awareness.cs:288,
# 377); creatures without one see 18 m, ACE's default (VisualAwarenessRange_Default).
#
# Usage: reference/scripts/data/awareness.sh > crates/ac-world/data/awareness.csv
set -e

SQL='SET SESSION max_execution_time=20000;
select f.object_Id, round(f.value, 1)
from weenie_properties_float f
join weenie w on w.class_Id = f.object_Id and w.type = 10
where f.type = 31
order by f.object_Id;'

cat <<'HEADER'
# Metres within which each creature notices a player (VisualAwarenessRange); 18 for one not listed.
# wcid,metres
# Regenerate with reference/scripts/data/awareness.sh (reads the ACE world database).
HEADER

docker exec ace-db sh -c \
  "mysql -uroot -p\"\$MYSQL_ROOT_PASSWORD\" -N --batch ace_world -e '$SQL'" \
  2>/dev/null |
  awk -F'\t' 'NF == 2 { printf "%s,%s\n", $1, $2 }'
