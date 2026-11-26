"""HITL staged write tools dispatching approved actions to AltPay via AltPayClient.

A draft freezes everything the collector sees on the approval card in `params`; approval executes
exactly those params, or nothing (ADR-003). `drafts` holds the shared plumbing, `outreach` the touches
(link reminder, call, scheduled message), `offers` the free offers (plan, Auto-Pay, reminder schedule)."""

from src.copilot.tools.write_tools.drafts import draft_stale_reasons
from src.copilot.tools.write_tools.offers import OfferAutopayTool, ProposePaymentPlanTool, SetReminderScheduleTool
from src.copilot.tools.write_tools.outreach import (
    PlaceOutboundCallTool,
    ScheduleMessageTool,
    SendPaymentLinkReminderTool,
)

__all__ = [
    "OfferAutopayTool",
    "PlaceOutboundCallTool",
    "ProposePaymentPlanTool",
    "ScheduleMessageTool",
    "SendPaymentLinkReminderTool",
    "SetReminderScheduleTool",
    "draft_stale_reasons",
]
