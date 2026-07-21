"""Verify the seeded data matches what Dashboard widgets will query."""
import os
import sqlite3
from datetime import date, timedelta

DB_PATH = os.path.join(
    os.environ.get("APPDATA", ""), "com.personal-os.desktop", "personal-os.db"
)

conn = sqlite3.connect(f"file:{DB_PATH}?immutable=1", uri=True)
c = conn.cursor()

# 1. ProjectsCard query: getProjects() — list all projects
print("=== ProjectsCard (getProjects) ===")
rows = c.execute(
    "SELECT id, title, owner, due_date, progress FROM projects ORDER BY title"
).fetchall()
for r in rows:
    print(f"  {r}")
print(f"  total: {len(rows)} projects")

# 2. WeekCalendar query: getDashboardWeekTasks() — this week's due subs
today = date.today()
weekday = today.weekday()  # Monday=0
monday = today - timedelta(days=weekday)
sunday = monday + timedelta(days=6)
print(f"\n=== WeekCalendar (getDashboardWeekTasks) ===")
print(f"  week range: {monday.isoformat()} ~ {sunday.isoformat()}")
rows = c.execute(
    """SELECT id, title, due_date, completed, main_id FROM task_subs
       WHERE due_date != ''
         AND substr(due_date, 1, 10) BETWEEN ? AND ?
       ORDER BY due_date ASC""",
    (monday.isoformat(), sunday.isoformat()),
).fetchall()
for r in rows:
    print(f"  {r}")
print(f"  total: {len(rows)} subs due this week")

# 3. Verify seeded project → phase → main → sub linkage is intact
print("\n=== Seeded project linkage check ===")
for title in ("Personal OS v2.0 迭代", "技术博客写作计划"):
    prow = c.execute(
        "SELECT id, title, progress FROM projects WHERE title = ?", (title,)
    ).fetchone()
    if not prow:
        print(f"  MISSING: {title}")
        continue
    pid = prow[0]
    phases = c.execute(
        "SELECT id, title, target_date FROM task_phases WHERE project_id = ?", (pid,)
    ).fetchall()
    mains_count = 0
    subs_count = 0
    for ph in phases:
        mains = c.execute(
            "SELECT id, title, status FROM task_mains WHERE phase_id = ?", (ph[0],)
        ).fetchall()
        mains_count += len(mains)
        for m in mains:
            subs = c.execute(
                "SELECT id, title, due_date, status FROM task_subs WHERE main_id = ?",
                (m[0],),
            ).fetchall()
            subs_count += len(subs)
    print(
        f"  {title}: progress={prow[2]}%, phases={len(phases)}, mains={mains_count}, subs={subs_count}"
    )

# 4. Dashboard sections (the "项目工作区" section should still be there)
print("\n=== Dashboard sections ===")
rows = c.execute(
    "SELECT id, title, section_type, sort_order, collapsed FROM dashboard_sections"
).fetchall()
for r in rows:
    print(f"  {r}")

# 5. Dashboard cards (check the projects section has cards or not)
print("\n=== Dashboard cards ===")
rows = c.execute(
    """SELECT c.id, c.section_id, c.card_type, s.title as section_title
       FROM dashboard_cards c JOIN dashboard_sections s ON c.section_id = s.id"""
).fetchall()
for r in rows:
    print(f"  {r}")

conn.close()
print("\n[done]")
