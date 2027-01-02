"""Parity check: the same requests against each backend, recorded so the two can be diffed.

Usage:
  parity.py run <base url> <out.json> [db container]   send every case, check each status the contract sets,
                                                        and save a snapshot
  parity.py diff <a.json> <b.json> [accepted.json]     list what differs, minus accepted differences

Run against a fresh database (run.sh makes one): the cases change data, and ids must come out the same.
With a db container whose Postgres logs every statement, each case also records the statements it caused.
"""
import base64
import hashlib
import hmac
import http.client
import json
import re
import subprocess
import sys
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path
from urllib.parse import urlsplit

# The dev secret both backends accept in dev (application-dev.yml, rust-backend/.env.example).
DEV_SECRET = b"springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod"
PASSWORD = "bench-password"
MAX_BODY = 16 * 1024
RECORDED_HEADERS = ["content-type", "allow", "accept", "www-authenticate", "cache-control", "pragma",
                    "expires", "x-content-type-options", "x-frame-options", "x-xss-protection"]
JSON = {"Content-Type": "application/json"}
MARK = "parity-mark:"
MARK_LINE = re.compile(r"statement: select '" + MARK + r"([\w-]+)'")
# Only the log's own statement lines: a DETAIL line's parameter values could contain "execute " too.
STATEMENT_LINE = re.compile(r"^springvue_app LOG:\s+(?:statement|execute [^:]+): (.*)$")


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def token(claims=None, alg="HS512", secret=DEV_SECRET, drop=(), tamper=False):
    """A token signed like the backends' own, with whatever changes a case needs."""
    now = int(time.time())
    body = {"iss": "springvue", "aud": "springvue-api", "sub": "alice", "iat": now, "exp": now + 600}
    body.update(claims or {})
    for key in drop:
        body.pop(key, None)
    head = b64url(json.dumps({"alg": alg}).encode())
    payload = b64url(json.dumps(body).encode())
    signing = f"{head}.{payload}".encode()
    if alg == "none":
        return f"{head}.{payload}."
    digest = {"HS256": hashlib.sha256, "HS384": hashlib.sha384, "HS512": hashlib.sha512}[alg]
    signature = b64url(hmac.new(secret, signing, digest).digest())
    if tamper:
        signature = ("A" if signature[0] != "A" else "B") + signature[1:]
    return f"{head}.{payload}.{signature}"


class Runner:
    def __init__(self, base_url, db_container=None):
        parts = urlsplit(base_url)
        self.host, self.port = parts.hostname, parts.port or 80
        self.db = db_container
        self.cases = []
        self.failures = []
        self.tokens = {}

    def case(self, name, method, path, body=None, headers=None, as_user="alice", expect=None, chunked=False):
        """Send one request; expect is the contract's status, or None where the contract doesn't set one."""
        sent = dict(headers or {})
        if as_user is not None:
            sent["Authorization"] = f"Bearer {self.tokens[as_user]}"
        data = body.encode() if isinstance(body, str) else body
        conn = http.client.HTTPConnection(self.host, self.port, timeout=30)
        if chunked:
            conn.request(method, path, body=iter([data]), headers=sent, encode_chunked=True)
        else:
            conn.request(method, path, body=data, headers=sent)
        response = conn.getresponse()
        raw = response.read()
        conn.close()
        result = {
            "name": name,
            "request": f"{method} {path}",
            "status": response.status,
            "headers": {h: header_value(h, response.getheader(h)) for h in RECORDED_HEADERS
                        if response.getheader(h) is not None},
            "body": mask(raw.decode("utf-8", errors="replace")),
        }
        if expect is not None and response.status != expect:
            self.failures.append(f"{name}: expected {expect}, got {response.status} {result['body'][:200]}")
        self.mark(str(len(self.cases)))
        self.cases.append(result)
        return json.loads(raw) if raw and response.getheader("content-type", "").endswith("json") else None

    def mark(self, label):
        """Logs a marker; a request's statements are the app's log lines between two markers."""
        if self.db:
            subprocess.run(["docker", "exec", self.db, "psql", "-q", "-U", "postgres", "-d", "springvue",
                            "-c", f"select '{MARK}{label}'"], check=True, capture_output=True)

    def login(self, user):
        reply = self.case(f"login as {user}", "POST", "/api/auth/login",
                          json.dumps({"username": user, "password": PASSWORD}), JSON, as_user=None, expect=200)
        self.tokens[user] = reply["token"]

    def attach_statements(self):
        """Splits the Postgres log at each case's marker and keeps the app role's statements, by kind."""
        if not self.db:
            return
        log = subprocess.run(["docker", "logs", self.db], capture_output=True, text=True).stderr
        current, by_case, started = [], [], False
        for line in log.splitlines():
            marker = MARK_LINE.search(line)
            if marker:
                # Everything before "start" is the backend starting up (Flyway, schema checks, the dev seed).
                if started:
                    by_case.append(current)
                started = True
                current = []
                continue
            statement = STATEMENT_LINE.match(line)
            if started and statement:
                kind = statement_kind(statement.group(1))
                if kind:
                    current.append(kind)
        for result, statements in zip(self.cases, by_case):
            result["sql"] = statements


def header_value(name, value):
    # Spring's Allow order changes between runs (it comes from a set), so compare the methods, not the order.
    if name == "allow":
        return ", ".join(sorted(m.strip() for m in value.split(",")))
    return value


def statement_kind(sql):
    """BEGIN READ ONLY, SELECT users, SELECT COUNT todos, UPDATE todos and so on: comparable across ORMs."""
    sql = sql.strip()
    words = sql.split()
    if not words or words[0].upper() == "SET":
        return None
    verb = words[0].upper()
    if verb in ("BEGIN", "COMMIT", "ROLLBACK", "START", "END"):
        return " ".join(w.upper() for w in words)
    table = re.search(r"\b(?:from|into|update)\s+(?:public\.)?\"?(\w+)", sql, re.IGNORECASE)
    name = table.group(1) if table else "?"
    if verb == "SELECT" and re.search(r"\bcount\s*\(", sql, re.IGNORECASE):
        return f"SELECT COUNT {name}"
    return f"{verb} {name}"


def mask(text):
    """Replaces values that differ on every run (tokens, the time a todo was just created) with placeholders."""
    try:
        value = json.loads(text)
    except ValueError:
        return text
    volatile = set()

    def walk(node):
        if isinstance(node, dict):
            for key, item in node.items():
                if key == "token" and isinstance(item, str):
                    volatile.add((item, "<token>"))
                # timestamp: Boot's old error body, which Java still sends for a 403 from the page chain.
                elif key in ("createdAt", "timestamp") and isinstance(item, str) and is_recent(item):
                    volatile.add((item, "<now>"))
                else:
                    walk(item)
        elif isinstance(node, list):
            for item in node:
                walk(item)

    walk(value)
    for original, placeholder in volatile:
        text = text.replace(json.dumps(original), json.dumps(placeholder))
    return text


def is_recent(stamp):
    try:
        when = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    except ValueError:
        return False
    return abs(datetime.now(timezone.utc) - when) < timedelta(minutes=10)


def run_cases(r):
    """Every contract case, in an order whose ids and data come out the same on every fresh database."""
    big_title = "a" * (MAX_BODY - len('{"title":""}'))
    r.case("no token", "GET", "/api/todos", as_user=None, expect=401)

    # Login (contract: 400 for blank or over-long input, 401 for bad credentials).
    def login(name, body, expect, headers=JSON):
        r.case(name, "POST", "/api/auth/login", body, headers, as_user=None, expect=expect)
    r.login("alice")
    r.login("bob")
    r.login("capped")
    login("login, wrong password", '{"username":"alice","password":"nope"}', 401)
    login("login, unknown user", '{"username":"nobody","password":"bench-password"}', 401)
    login("login, padded username", '{"username":"  alice  ","password":"bench-password"}', 200)
    login("login, blank username", '{"username":"   ","password":"bench-password"}', 400)
    login("login, missing password", '{"username":"alice"}', 400)
    login("login, 72-byte password", json.dumps({"username": "alice", "password": "a" * 72}), 401)
    login("login, 73-byte password", json.dumps({"username": "alice", "password": "a" * 73}), 400)
    login("login, 73 bytes in 37 characters", json.dumps({"username": "alice", "password": "é" * 36 + "a"},
                                                         ensure_ascii=False), 400)
    login("login, 256-character username", json.dumps({"username": "a" * 256, "password": "x"}), 400)
    login("login, NUL in username", r'{"username":"al\u0000ice","password":"bench-password"}', 400)
    login("login, number for username", '{"username":5,"password":"bench-password"}', 400)
    login("login, array body", '["alice","bench-password"]', 400)
    login("login, broken JSON", '{"username":', 400)
    login("login, empty body", "", 400)
    login("login, text/plain", '{"username":"alice","password":"bench-password"}', 415,
          {"Content-Type": "text/plain"})
    login("login, no content type", '{"username":"alice","password":"bench-password"}', 415, {})
    login("login, unparseable content type", '{"username":"alice","password":"bench-password"}', 415,
          {"Content-Type": "garbage"})
    login("login, text/json", '{"username":"alice","password":"bench-password"}', None,
          {"Content-Type": "text/json"})
    r.case("login, GET", "GET", "/api/auth/login", as_user=None)
    r.case("login, trailing slash", "POST", "/api/auth/login/",
           '{"username":"alice","password":"bench-password"}', JSON, as_user=None, expect=401)
    r.case("login, upper case path", "POST", "/API/auth/login",
           '{"username":"alice","password":"bench-password"}', JSON, as_user=None)

    # Tokens: every bad one is a 401, the same as no token.
    bad_tokens = {
        "expired": token({"exp": int(time.time()) - 1}),
        "no exp": token(drop=["exp"]),
        "not yet valid": token({"nbf": int(time.time()) + 600}),
        "wrong issuer": token({"iss": "someone-else"}),
        "wrong audience": token({"aud": "someone-else"}),
        "no subject": token(drop=["sub"]),
        "blank subject": token({"sub": " "}),
        "deleted user": token({"sub": "ghost"}),
        "HS256": token(alg="HS256"),
        "HS384": token(alg="HS384"),
        "alg none": token(alg="none"),
        "tampered signature": token(tamper=True),
        "other secret": token(secret=b"x" * 64),
        "garbage": "not.a.token",
    }
    for label, value in bad_tokens.items():
        r.case(f"token, {label}", "GET", "/api/todos", headers={"Authorization": f"Bearer {value}"},
               as_user=None, expect=401)
    r.case("token, lower-case bearer", "GET", "/api/todos",
           headers={"Authorization": f"bearer {r.tokens['alice']}"}, as_user=None, expect=401)
    r.case("token, valid one made here", "GET", "/api/todos", headers={"Authorization": f"Bearer {token()}"},
           as_user=None, expect=200)

    # Reading.
    r.case("list", "GET", "/api/todos", expect=200)
    r.case("get own", "GET", "/api/todos/3", expect=200)
    r.case("get another user's", "GET", "/api/todos/4", expect=404)
    r.case("get missing", "GET", "/api/todos/999999", expect=404)
    r.case("get, id not a number", "GET", "/api/todos/abc", expect=400)
    r.case("get, id overflows", "GET", "/api/todos/99999999999999999999", expect=400)
    r.case("head list", "HEAD", "/api/todos")

    # Creating (contract: 201; 400 for a bad title; 409 at the cap; 413 over 16 KB, before the token check).
    def create(name, body, expect, as_user="alice", headers=JSON):
        return r.case(name, "POST", "/api/todos", body, headers, as_user=as_user, expect=expect)
    milk = create("create", '{"title":"milk"}', 201)
    create("create, padded with Unicode spaces", json.dumps({"title": "\u00a0\u2003 eggs \u00a0"}), 201)
    create("create, 255 emoji", json.dumps({"title": "😀" * 255}, ensure_ascii=False), 201)
    create("create, unknown field", '{"title":"bread","color":"red"}', 201)
    create("create, 256 emoji", json.dumps({"title": "😀" * 256}, ensure_ascii=False), 400)
    create("create, blank title", '{"title":"   "}', 400)
    create("create, only non-breaking spaces", json.dumps({"title": "\u00a0\u00a0"}), 400)
    create("create, missing title", "{}", 400)
    create("create, null title", '{"title":null}', 400)
    create("create, number title", '{"title":5}', 400)
    create("create, NUL in title", r'{"title":"a\u0000b"}', 400)
    create("create, half a surrogate pair", r'{"title":"\ud800"}', 400)
    create("create, array body", '["milk"]', 400)
    create("create, broken JSON", '{"title":', 400)
    create("create, text/plain", '{"title":"milk"}', 415, headers={"Content-Type": "text/plain"})
    create("create, body at 16 KB", json.dumps({"title": big_title}, separators=(",", ":")), 400)
    create("create, body over 16 KB", json.dumps({"title": big_title + "a"}, separators=(",", ":")), 413)
    r.case("create, chunked body over 16 KB", "POST", "/api/todos", json.dumps({"title": big_title + "a"}, separators=(",", ":")), JSON,
           expect=413, chunked=True)
    create("create, over 16 KB without a token", json.dumps({"title": big_title + "a"}, separators=(",", ":")), 413, as_user=None)
    create("create, at the cap", '{"title":"one more"}', 409, as_user="capped")
    create("create, no token", '{"title":"milk"}', 401, as_user=None)

    # Updating (contract: only given fields change; 400 for a bad title; 404 for another user's or a missing one).
    milk_id = milk["id"] if milk else 0
    def update(name, todo_id, body, expect, as_user="alice"):
        r.case(name, "PUT", f"/api/todos/{todo_id}", body, JSON, as_user=as_user, expect=expect)
    update("update title", milk_id, '{"title":"oat milk"}', 200)
    update("update completed", milk_id, '{"completed":true}', 200)
    update("update both", milk_id, '{"title":"milk","completed":false}', 200)
    update("update nothing", milk_id, "{}", 200)
    update("update to the same values", milk_id, '{"title":"milk","completed":false}', 200)
    update("update, blank title", milk_id, '{"title":"  "}', 400)
    update("update, string for completed", milk_id, '{"completed":"true"}', 400)
    update("update another user's", 4, '{"title":"mine now"}', 404)
    update("update missing", 999999, '{"title":"x"}', 404)
    update("update missing, bad title", 999999, '{"title":"  "}', 400)
    update("update, bad id and bad body", "abc", "{", 400)

    # Deleting.
    r.case("delete another user's", "DELETE", "/api/todos/4", expect=404)
    r.case("delete own", "DELETE", f"/api/todos/{milk_id}", expect=204)
    r.case("delete again", "DELETE", f"/api/todos/{milk_id}", expect=404)
    r.case("get deleted", "GET", f"/api/todos/{milk_id}", expect=404)
    r.case("list after changes", "GET", "/api/todos", expect=200)

    # Methods and paths no route has.
    r.case("PATCH a todo", "PATCH", "/api/todos/3", '{"title":"x"}', JSON, expect=405)
    r.case("DELETE the list", "DELETE", "/api/todos", expect=405)
    r.case("unknown path", "GET", "/api/nope", expect=404)
    r.case("unknown path, no token", "GET", "/api/nope", as_user=None, expect=401)
    for path in ["/api/todos;x=1", "/api//todos", "/api/todos/%2F3", "/api/todos/%5C3", "/api/todos/..;/3"]:
        r.case(f"rejected path {path}", "GET", path, expect=400)
    r.case("dot segments", "GET", "/api/todos/../todos/3")

    # ADR-1 (Phase 7): the rest of Spring Security's firewall, which runs after the size check and
    # before the token check, plus OPTIONS, HEAD, the BOM and how Spring reads an id.
    for path in ["/api/todos%3Bx", "/api/todos/%253", "/api/todos/%2e", "/api/todos/./3", "/api/todos/3/.",
                 "/api/todos/%0a", "/api/todos/%E2%80%A8", "/api/%2e%2e/api/todos"]:
        r.case(f"rejected path {path}", "GET", path, expect=400)
    # Tomcat refuses these before Spring, with its own HTML page.
    for path in ["/api/todos/%00", "/api/todos/%zz"]:
        r.case(f"rejected path {path}", "GET", path, expect=400)
    r.case("rejected path, no token", "GET", "/api/todos;x=1", as_user=None, expect=400)
    r.case("rejected path, body too big", "POST", "/api/todos;x=1", '{"title":"' + big_title + 'a"}', JSON,
           as_user=None, expect=413)
    r.case("unknown method", "FOO", "/api/todos", expect=400)
    r.case("unknown method, no token", "FOO", "/api/todos", as_user=None, expect=400)
    r.case("TRACE, no token", "TRACE", "/api/todos", as_user=None, expect=405)
    r.case("CONNECT", "CONNECT", "/api/todos")
    r.case("OPTIONS login", "OPTIONS", "/api/auth/login")
    r.case("login, encoded letter in path", "POST", "/api/auth/%6Cogin",
           '{"username":"alice","password":"bench-password"}', JSON, as_user=None, expect=200)
    r.case("login, encoded slash in path", "POST", "/api/auth/login%2F",
           '{"username":"alice","password":"bench-password"}', JSON, as_user=None, expect=400)
    r.case("OPTIONS the list", "OPTIONS", "/api/todos", expect=200)
    r.case("OPTIONS a todo", "OPTIONS", "/api/todos/3", expect=200)
    r.case("OPTIONS, no token", "OPTIONS", "/api/todos/3", as_user=None, expect=401)
    r.case("head a todo", "HEAD", "/api/todos/3", expect=200)
    create("create, BOM first", b'\xef\xbb\xbf{"title":"bom"}', 201)
    create("create, half emoji in an ignored field", r'{"title":"ignored","x":"\ud800"}', 201)
    create("create, Latin-1 with its charset", '{"title":"caf\u00e9"}'.encode("latin-1"), None,
           headers={"Content-Type": "application/json;charset=ISO-8859-1"})
    # Spring strips whitespace anywhere in an id and reads hex and any Unicode digit (NumberUtils).
    for label, raw_id, expect in [("hex", "0x3", 200), ("hash hex", "%233", 200), ("negative hex", "-0x3", 404),
                                  ("padded", "%203%09", 200), ("space inside", "3%200", 404),
                                  ("full-width digit", "%EF%BC%93", 200), ("only a space", "%20", 400),
                                  ("non-breaking space", "%C2%A03", 400)]:
        r.case(f"get, id {label}", "GET", f"/api/todos/{raw_id}", expect=expect)


def run(base_url, out, db=None):
    runner = Runner(base_url, db)
    runner.mark("start")
    run_cases(runner)
    runner.attach_statements()
    Path(out).write_text(json.dumps({"baseUrl": base_url, "cases": runner.cases}, indent=2, ensure_ascii=False) + "\n")
    print(f"{len(runner.cases)} cases, {len(runner.failures)} off the contract. Wrote {out}")
    for failure in runner.failures:
        print(f"  {failure}")
    return 1 if runner.failures else 0


def diff(a_path, b_path, accepted_path=None):
    a = {c["name"]: c for c in json.loads(Path(a_path).read_text())["cases"]}
    b = {c["name"]: c for c in json.loads(Path(b_path).read_text())["cases"]}
    accepted = {}
    if accepted_path:
        for entry in json.loads(Path(accepted_path).read_text()):
            accepted[(entry["case"], entry["field"])] = entry["reason"]
    differences, allowed = [], []
    for name in a.keys() | b.keys():
        if name not in a or name not in b:
            differences.append(f"{name}: only in {'A' if name in a else 'B'}")
            continue
        ca, cb = a[name], b[name]
        fields = {"status": (ca["status"], cb["status"]), "body": (ca["body"], cb["body"]),
                  "sql": (ca.get("sql"), cb.get("sql"))}
        for header in set(ca["headers"]) | set(cb["headers"]):
            fields[f"headers.{header}"] = (ca["headers"].get(header), cb["headers"].get(header))
        for field, (va, vb) in fields.items():
            if va == vb:
                continue
            line = f"{name} [{field}]: A {va!r} / B {vb!r}"
            (allowed if (name, field) in accepted else differences).append(line)
    for line in sorted(allowed):
        print(f"accepted  {line}")
    for line in sorted(differences):
        print(f"DIFFERENT {line}")
    print(f"{len(differences)} difference(s), {len(allowed)} accepted.")
    return 1 if differences else 0


def main():
    if len(sys.argv) >= 4 and sys.argv[1] == "run":
        return run(*sys.argv[2:5])
    if len(sys.argv) >= 4 and sys.argv[1] == "diff":
        return diff(*sys.argv[2:5])
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
