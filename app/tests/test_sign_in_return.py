"""Signing in returns to the page that asked for it, and never to another site."""

import pytest
from starlette.testclient import TestClient

import app.main as m


@pytest.fixture
def client(monkeypatch):
    user = {"username": "sam"}
    monkeypatch.setattr(m.auth, "authenticate", lambda name, password: user)
    monkeypatch.setattr(m.auth, "issue_session", lambda *_a, **_k: "session")
    monkeypatch.setattr(m.auth, "host_allowed", lambda host: True)
    monkeypatch.setattr("app.api.account.unlock_if_linked", lambda *_a: None)
    return TestClient(m.app, follow_redirects=False)


def lands_on(client, asked: str) -> str:
    form = {"username": "sam", "password": "x", "next": asked}
    return client.post("/api/auth/login", data=form).headers["location"]


@pytest.mark.parametrize("own", ["/", "/1/tree", "/2/search?q=a%2Fb&page=2"])
def test_returns_to_the_page_that_asked(client, own):
    assert lands_on(client, own) == own


@pytest.mark.parametrize("other", ["https://evil.example", "//evil.example", "/\\evil.example",
                                   "\\\\evil.example", "/\t/evil.example", "evil.example", ""])
def test_never_leaves_the_app(client, other):
    assert lands_on(client, other) == "/"
