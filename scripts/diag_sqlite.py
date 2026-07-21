"""Diagnostic: figure out why sqlite3.connect fails in com.personal-os.desktop dir."""
import os
import sqlite3
import sys

APPDATA = os.environ.get("APPDATA", "")
TARGET_DIR = os.path.join(APPDATA, "com.personal-os.desktop")
PROJ_TMP_DIR = r"F:\mywork\personal-os\sqltmp"
os.makedirs(PROJ_TMP_DIR, exist_ok=True)

print(f"Python: {sys.version}")
print(f"sqlite lib: {sqlite3.sqlite_version}")
print(f"target dir: {TARGET_DIR}")
print(f"target dir exists: {os.path.exists(TARGET_DIR)}")

# Test 1: create db in target dir with default settings
test1 = os.path.join(TARGET_DIR, "diag1.db")
print(f"\n[Test 1] create {test1}")
try:
    c = sqlite3.connect(test1)
    c.execute("CREATE TABLE t(x)")
    c.commit()
    c.close()
    print("  OK")
    os.remove(test1)
except Exception as e:
    print(f"  FAIL: {type(e).__name__}: {e}")

# Test 2: create db in target dir with PRAGMA temp_store_directory
test2 = os.path.join(TARGET_DIR, "diag2.db")
print(f"\n[Test 2] create {test2} with temp_store_directory={PROJ_TMP_DIR}")
try:
    c = sqlite3.connect(test2)
    c.execute(f'PRAGMA temp_store_directory = "{PROJ_TMP_DIR}"')
    c.execute("CREATE TABLE t(x)")
    c.commit()
    c.close()
    print("  OK")
    os.remove(test2)
except Exception as e:
    print(f"  FAIL: {type(e).__name__}: {e}")

# Test 3: backup db to fresh file in target dir
test3 = os.path.join(TARGET_DIR, "diag3.db")
orig = os.path.join(TARGET_DIR, "personal-os.db")
print(f"\n[Test 3] backup {orig} -> {test3}")
try:
    src = sqlite3.connect(f"file:{orig}?immutable=1", uri=True)
    dst = sqlite3.connect(test3)
    src.backup(dst)
    dst.close()
    src.close()
    print("  backup OK")
    # Now try to write
    c = sqlite3.connect(test3)
    c.execute("INSERT INTO projects (id, title) VALUES ('diag-test', 'Diag')")
    c.commit()
    c.close()
    print("  write OK")
    os.remove(test3)
except Exception as e:
    print(f"  FAIL: {type(e).__name__}: {e}")
    if os.path.exists(test3):
        os.remove(test3)

# Test 4: backup to PROJ_TMP_DIR then modify there
test4 = os.path.join(PROJ_TMP_DIR, "diag4.db")
print(f"\n[Test 4] backup {orig} -> {test4} (in project tmp dir)")
try:
    src = sqlite3.connect(f"file:{orig}?immutable=1", uri=True)
    dst = sqlite3.connect(test4)
    src.backup(dst)
    dst.close()
    src.close()
    print("  backup OK")
    c = sqlite3.connect(test4)
    c.execute("INSERT INTO projects (id, title) VALUES ('diag-test', 'Diag')")
    c.commit()
    c.close()
    print("  write OK")
    c = sqlite3.connect(test4)
    rows = c.execute("SELECT id, title FROM projects").fetchall()
    print(f"  rows: {rows}")
    c.close()
    os.remove(test4)
except Exception as e:
    print(f"  FAIL: {type(e).__name__}: {e}")
    if os.path.exists(test4):
        os.remove(test4)

# Test 5: check if Windows Defender is blocking — try with mode=ro then copy file
test5 = os.path.join(TARGET_DIR, "diag5.db")
print(f"\n[Test 5] copy orig file to {test5} via shutil")
import shutil
try:
    shutil.copy2(orig, test5)
    print(f"  copy OK, size={os.path.getsize(test5)}")
    c = sqlite3.connect(f"file:{test5}?mode=ro", uri=True)
    rows = c.execute("SELECT COUNT(*) FROM projects").fetchone()
    print(f"  read OK, projects: {rows[0]}")
    c.close()
    # Try write
    c = sqlite3.connect(test5)
    c.execute("INSERT INTO projects (id, title) VALUES ('diag-test', 'Diag')")
    c.commit()
    c.close()
    print("  write OK")
    os.remove(test5)
except Exception as e:
    print(f"  FAIL: {type(e).__name__}: {e}")
    if os.path.exists(test5):
        os.remove(test5)

print("\nDone.")
