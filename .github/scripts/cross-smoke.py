import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request


def main():
  directory = Path(sys.argv[1]).resolve()
  suffix = ".exe" if os.name == "nt" else ""
  listing = directory / ("list" + suffix)
  executable = directory / ("windbot" + suffix)
  if os.name != "nt":
    listing.chmod(0o755)
    executable.chmod(0o755)
  result = subprocess.run([str(listing)], capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=60)
  if result.returncode:
    raise RuntimeError(f"list exited {result.returncode}\n{result.stdout}\n{result.stderr}")
  bots = json.loads(result.stdout)
  assert isinstance(bots, list) and bots, "No registered bots"
  assert all(isinstance(bot, list) and len(bot) == 5 for bot in bots)
  print(f"NativeAOT initialized, {len(bots)} bot registrations returned")
  abi = directory / ("abi-smoke" + suffix)
  if os.name != "nt":
    abi.chmod(0o755)
  result = subprocess.run([str(abi)], capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=60)
  if result.returncode:
    raise RuntimeError(f"ABI probe exited {result.returncode}\n{result.stdout}\n{result.stderr}")
  assert json.loads(result.stdout) == bots
  print("Rust panic unwinding and NativeAOT coexistence passed")

  invalid = subprocess.run([str(executable), "ServerMode=invalid"],
                           capture_output=True, text=True, encoding="utf-8",
                           errors="replace", timeout=60)
  assert invalid.returncode == 1, invalid
  assert "ServerMode" in invalid.stdout + invalid.stderr, invalid

  with tempfile.TemporaryDirectory(prefix="windbot-smoke-") as temporary:
    database = Path(temporary) / "cards.cdb"
    with sqlite3.connect(database) as connection:
      connection.execute("CREATE TABLE datas (id INTEGER PRIMARY KEY, ot INTEGER, alias INTEGER, "
                         "setcode INTEGER, type INTEGER, atk INTEGER, def INTEGER, level INTEGER, "
                         "race INTEGER, attribute INTEGER, category INTEGER)")
      strings = ", ".join(f"str{i} TEXT" for i in range(1, 17))
      connection.execute(f"CREATE TABLE texts (id INTEGER PRIMARY KEY, name TEXT, desc TEXT, {strings})")
      connection.executemany("INSERT INTO datas VALUES (?, 3, 0, 0, 17, 1000, 1000, 4, 1, 1, 0)",
                             ((code,) for code in range(1, 8193)))
      connection.executemany("INSERT INTO texts VALUES (" + ",".join("?" for _ in range(19)) + ")",
                             ([code, f"Smoke card {code}", "Synthetic runtime check"] + [""] * 16
                              for code in range(1, 8193)))
    connection.close()
    with socket.socket() as probe:
      probe.bind(("127.0.0.1", 0))
      port = probe.getsockname()[1]
    log = directory / "server-smoke.log"
    with log.open("w", encoding="utf-8") as output:
      server = subprocess.Popen([str(executable), "ServerMode=True", f"ServerPort={port}",
                                 f"CardDataPath={database}"], stdout=output, stderr=subprocess.STDOUT,
                                cwd=temporary)
      try:
        deadline = time.monotonic() + 60
        while True:
          if server.poll() is not None:
            raise RuntimeError(f"Server exited {server.returncode}\n{log.read_text(encoding='utf-8', errors='replace')}")
          try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/bots.json", timeout=2) as response:
              payload = json.load(response)
            assert isinstance(payload, dict) and payload.get("windbots"), payload
            print("SQLite loading, Rust/C# FFI, HTTP server and JSON serialization passed")
            break
          except (urllib.error.URLError, TimeoutError):
            if time.monotonic() >= deadline:
              raise RuntimeError(f"Server did not become ready\n{log.read_text(encoding='utf-8', errors='replace')}")
            time.sleep(0.25)
      finally:
        server.terminate()
        try:
          server.wait(timeout=10)
        except subprocess.TimeoutExpired:
          server.kill()
          server.wait(timeout=10)


if __name__ == "__main__":
  main()
