"""Check current database state for dashboard linkage diagnosis."""
import sqlite3
import os

db_path = os.path.join(os.environ.get('APPDATA', ''), 'com.personal-os.desktop', 'personal-os.db')
conn = sqlite3.connect(db_path)
c = conn.cursor()

tables = ['projects', 'task_phases', 'task_mains', 'task_subs', 'dashboard_sections', 'dashboard_cards']
print("=== Table counts ===")
for t in tables:
    try:
        count = c.execute(f"SELECT COUNT(*) FROM {t}").fetchone()[0]
        print(f"  {t}: {count}")
    except Exception as e:
        print(f"  {t}: ERROR - {e}")

print("\n=== Projects ===")
for row in c.execute("SELECT id, title, progress, due_date FROM projects LIMIT 10"):
    print(f"  {row}")

print("\n=== Task subs with due_date ===")
for row in c.execute("SELECT id, title, due_date, completed, main_id FROM task_subs WHERE due_date != '' LIMIT 10"):
    print(f"  {row}")

print("\n=== Dashboard sections ===")
for row in c.execute("SELECT id, title, section_type, sort_order, collapsed FROM dashboard_sections"):
    print(f"  {row}")

print("\n=== Dashboard cards ===")
for row in c.execute("SELECT id, section_id, card_type, content FROM dashboard_cards"):
    print(f"  {row}")

conn.close()
