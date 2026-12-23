"""Start KopiaLens as ``main.py`` does, comparing every answer with the shape its route declares.

Test runs only. Answers go out untouched; a disagreement is written to the file named by
``KOPIALENS_ANSWER_LOG``, and ``conftest.py`` fails the test that caused it.
"""

from __future__ import annotations

import json
import os
import runpy
import sys
from pathlib import Path

APP_ROOT = Path(__file__).resolve().parents[3]
if str(APP_ROOT) not in sys.path:
    sys.path.insert(0, str(APP_ROOT))


class AnswerCheck:
    def __init__(self, app, log: str):
        self.app, self.log, self.seen = app, log, set()

    async def __call__(self, scope, receive, send):
        if scope["type"] != "http" or not scope["path"].startswith("/api/"):
            return await self.app(scope, receive, send)
        parts, ok = [], False

        async def watched(message):
            nonlocal ok
            if message["type"] == "http.response.start":
                ok = message["status"] == 200
            elif ok:
                parts.append(message.get("body", b""))
            await send(message)

        await self.app(scope, receive, watched)
        shape = getattr(scope.get("endpoint"), "answer_shape", None)
        if ok and shape is not None:
            self.check(f"{scope['method']} {scope['path']}", scope["endpoint"], shape, b"".join(parts))

    def check(self, route: str, endpoint, shape, body: bytes) -> None:
        from app.tests.answer_check import problems
        found = problems(shape, body)
        name = f"{endpoint.__module__.rsplit('.', 1)[-1]}.{endpoint.__name__}"
        if found or name not in self.seen:
            self.seen.add(name)
            with open(self.log, "a", encoding="utf-8") as fh:
                fh.write(json.dumps({"route": route, "endpoint": name, "problems": found}) + "\n")


def run() -> None:
    from app.main import app
    app.add_middleware(AnswerCheck, log=os.environ["KOPIALENS_ANSWER_LOG"])
    sys.argv = [str(APP_ROOT / "main.py")]
    runpy.run_path(sys.argv[0], run_name="__main__")


if __name__ == "__main__":
    run()
