"""Missing tools and supplies onto a Home Assistant to-do list (D-177).

The bridge decides what is missing (Rust); this only copies its list to
the chosen to-do entity (default `todo.shopping_list`) and back:

- a missing item is added once (an item already on the list with the same
  text is adopted, not added again);
- ticking it off in Home Assistant marks it bought in Housewright, which
  records it in the household's tools and supplies;
- an item bought in the app is ticked off on the list;
- an item deleted from the list is not added again until it is bought and
  goes missing again.

What was added is remembered in Home Assistant's own storage, so a
restart does not add everything twice.
"""

from __future__ import annotations

import asyncio
import logging
from typing import Any

from homeassistant.core import HomeAssistant
from homeassistant.helpers.storage import Store

from .api import BridgeClient, BridgeError
from .const import CONF_SHOPPING_ENTITY, CONF_SHOPPING_SYNC, DEFAULT_SHOPPING_ENTITY, DOMAIN

_LOGGER = logging.getLogger(__name__)
STORAGE_VERSION = 1


class ShoppingSync:
    """Keeps one to-do list in step with the bridge's shopping list."""

    def __init__(
        self, hass: HomeAssistant, entry_id: str, options: dict[str, Any], client: BridgeClient
    ) -> None:
        self.hass = hass
        self.client = client
        self.enabled = bool(options.get(CONF_SHOPPING_SYNC, True))
        self.target = options.get(CONF_SHOPPING_ENTITY) or DEFAULT_SHOPPING_ENTITY
        self._store: Store[dict[str, Any]] = Store(
            hass, STORAGE_VERSION, f"{DOMAIN}.shopping.{entry_id}"
        )
        self._added: dict[str, str] = {}
        self._dismissed: set[str] = set()
        self._lock = asyncio.Lock()
        self._warned = False

    async def async_load(self) -> None:
        data = await self._store.async_load() or {}
        self._added = dict(data.get("added", {}))
        self._dismissed = set(data.get("dismissed", []))

    async def _save(self) -> None:
        await self._store.async_save({"added": self._added, "dismissed": sorted(self._dismissed)})

    async def _items(self) -> list[dict[str, Any]]:
        resp = await self.hass.services.async_call(
            "todo",
            "get_items",
            {"entity_id": self.target},
            blocking=True,
            return_response=True,
        )
        found: Any = (resp or {}).get(self.target) or {}
        return [i for i in found.get("items", []) if isinstance(i, dict)]

    async def _todo(self, service: str, data: dict[str, Any]) -> None:
        await self.hass.services.async_call(
            "todo", service, {"entity_id": self.target, **data}, blocking=True
        )

    async def async_sync(self, missing: list[dict[str, Any]]) -> bool:
        """Bring the list in step. Returns True when something was marked
        bought (so the caller refreshes)."""
        if not self.enabled:
            return False
        if self.hass.states.get(self.target) is None:
            if not self._warned:
                _LOGGER.info(
                    "Housewright: %s does not exist, so missing supplies are not added to it",
                    self.target,
                )
                self._warned = True
            return False
        bought = False
        async with self._lock:
            try:
                items = await self._items()
            except Exception as err:  # a to-do entity we do not own may fail any way
                _LOGGER.warning("Housewright: could not read %s: %s", self.target, err)
                return False
            by_text = {str(i.get("summary", "")).casefold(): i for i in items}
            current = {m["key"]: m for m in missing}
            for key, text in list(self._added.items()):
                item = by_text.get(text.casefold())
                if item is None:
                    # Deleted in Home Assistant: leave it off while missing.
                    del self._added[key]
                    if key in current:
                        self._dismissed.add(key)
                    continue
                if item.get("status") == "completed":
                    del self._added[key]
                    if key in current:
                        try:
                            await self.client.bought(key, current[key].get("qty"))
                            bought = True
                        except BridgeError as err:
                            _LOGGER.warning("Housewright: could not mark %s bought: %s", text, err)
                    continue
                ref = item.get("uid") or text
                if key not in current:
                    # Bought in the app (or no longer needed): tick it off.
                    await self._todo("update_item", {"item": ref, "status": "completed"})
                    del self._added[key]
                    continue
                want = current[key]["text"]
                if want != text:
                    await self._todo("update_item", {"item": ref, "rename": want})
                    self._added[key] = want
            self._dismissed &= set(current)
            for key, m in current.items():
                if key in self._added or key in self._dismissed:
                    continue
                same = by_text.get(m["text"].casefold()) or by_text.get(m["name"].casefold())
                if same is not None and same.get("status") != "completed":
                    self._added[key] = same["summary"]
                    continue
                await self._todo("add_item", {"item": m["text"]})
                self._added[key] = m["text"]
            await self._save()
        return bought
