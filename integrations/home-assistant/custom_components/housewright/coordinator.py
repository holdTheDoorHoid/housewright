"""Polls the bridge for the household's tasks, things and people."""

from __future__ import annotations

from dataclasses import dataclass, field
from datetime import timedelta
import logging
from typing import Any

from homeassistant.config_entries import ConfigEntry
from homeassistant.core import HomeAssistant
from homeassistant.exceptions import ConfigEntryAuthFailed
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator, UpdateFailed

from .api import BridgeAuthError, BridgeClient, BridgeError
from .const import (
    CONF_SCAN_INTERVAL,
    DEFAULT_SCAN_INTERVAL,
    DOMAIN,
    EVENT_TASK_DONE,
    EVENT_TASK_DUE,
    MIN_SCAN_INTERVAL,
)

_LOGGER = logging.getLogger(__name__)


@dataclass
class Snapshot:
    """One poll's worth of data."""

    status: dict[str, Any]
    tasks: dict[str, dict[str, Any]] = field(default_factory=dict)
    items: dict[str, dict[str, Any]] = field(default_factory=dict)
    members: list[dict[str, Any]] = field(default_factory=list)
    # Missing tools and supplies for tasks coming due (D-177).
    shopping: list[dict[str, Any]] = field(default_factory=list)

    @property
    def household(self) -> str:
        return self.status.get("household") or "Housewright"


type HousewrightConfigEntry = ConfigEntry[HousewrightCoordinator]


class HousewrightCoordinator(DataUpdateCoordinator[Snapshot]):
    """Fetches `/api/v1/snapshot` every minute (by default)."""

    config_entry: HousewrightConfigEntry

    def __init__(
        self, hass: HomeAssistant, entry: HousewrightConfigEntry, client: BridgeClient
    ) -> None:
        seconds = max(
            MIN_SCAN_INTERVAL,
            int(entry.options.get(CONF_SCAN_INTERVAL, DEFAULT_SCAN_INTERVAL)),
        )
        super().__init__(
            hass,
            _LOGGER,
            config_entry=entry,
            name=DOMAIN,
            update_interval=timedelta(seconds=seconds),
        )
        self.client = client
        # Set up in __init__.py: copies missing supplies to a to-do list.
        self.shopping: Any = None

    async def _async_update_data(self) -> Snapshot:
        try:
            data = await self.client.snapshot()
        except BridgeAuthError as err:
            raise ConfigEntryAuthFailed(err.message) from err
        except BridgeError as err:
            raise UpdateFailed(err.message) from err
        new = Snapshot(
            status=data["status"],
            tasks={t["id"]: t for t in data["tasks"]},
            items={i["id"]: i for i in data["items"]},
            members=data["members"],
            shopping=(data.get("shopping") or {}).get("items", []),
        )
        fire_task_events(self.hass, self.data, new)
        return new


DUE_STATES = ("due", "overdue")


def task_event_data(task: dict[str, Any]) -> dict[str, Any]:
    """What an automation gets with each event: enough to word a notification."""
    keys = (
        "title",
        "state",
        "due",
        "last_done",
        "owner_id",
        "owner_name",
        "item_name",
        "room_name",
        "minutes",
        "priority",
    )
    return {"task_id": task["id"], **{k: task.get(k) for k in keys}}


def fire_task_events(hass: HomeAssistant, old: Snapshot | None, new: Snapshot) -> None:
    """Fire `housewright_task_due` when a task becomes due and
    `housewright_task_done` when it is marked done (D-317). Nothing on the
    first poll after a start: what was already so is not news."""
    if old is None:
        return
    for task_id, task in new.tasks.items():
        # A task new since the last poll (switched on by a leak alert, say)
        # that is already due is news too.
        before = old.tasks.get(task_id) or {}
        if before and task.get("last_done") and task.get("last_done") != before.get("last_done"):
            hass.bus.async_fire(EVENT_TASK_DONE, task_event_data(task))
        if task.get("state") in DUE_STATES and before.get("state") not in DUE_STATES:
            hass.bus.async_fire(EVENT_TASK_DUE, task_event_data(task))
