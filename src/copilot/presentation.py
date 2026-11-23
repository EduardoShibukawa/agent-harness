"""Answer presentation: reply language (en/pt) and hiding internal IDs.

The deterministic engine answers in Portuguese when the question is in Portuguese (at least for the
seven collector questions from the brief), and every answer shows invoice numbers (QL-…) and contact
names instead of internal IDs (`inv_…`, `con_…`, `apr_…`). Figures are never recomputed here: they
come from the same gold read-tool payloads as the English answers.
"""

from __future__ import annotations

import re
from typing import TYPE_CHECKING, Any

from src.copilot.tools.base import fmt_money

if TYPE_CHECKING:
    from src.copilot.tools.base import ToolContext
    from src.knowledge.retriever import HybridContext

_ID_PREFIXES = "inv|con|cus|apr|pay|po|tch|lnk|rpay|pln|apo|sch"
_ID_LABELS = {
    "apr": "this draft",
    "cus": "this customer",
    "pay": "the payment",
    "po": "the payout",
    "tch": "the touch",
    "lnk": "the payment link",
    "rpay": "the payment",
    "pln": "the payment plan",
    "apo": "the Auto-Pay offer",
    "sch": "the scheduled message",
}


def humanize_ids(text: str, ctx: "HybridContext") -> str:
    """Replace internal IDs (inv_/con_/pay_/po_/tch_/lnk_/…) with QL numbers, names or plain words."""
    if not text:
        return text
    inv_num = {i["invoice_id"].lower(): str(i["number"]) for i in ctx.invoices}
    con_name = {c["contact_id"].lower(): str(c["name"]) for c in ctx.contacts}
    # "(`con_x`, `email`)" -> "(`email`)"; "(`inv_x`)" / "(`pay_x`)" -> ""
    out = re.sub(rf"`?(?:{_ID_PREFIXES})_[a-z0-9]+`?,\s*", "", text, flags=re.IGNORECASE)
    out = re.sub(rf"\s*\(\s*`?(?:{_ID_PREFIXES})_[a-z0-9]+`?\s*\)", "", out, flags=re.IGNORECASE)

    def _bare(match: re.Match[str]) -> str:
        token = match.group(1).lower()
        prefix = token.split("_", 1)[0]
        if prefix == "inv":
            return inv_num.get(token, "the invoice")
        if prefix == "con":
            return con_name.get(token, "the contact")
        return _ID_LABELS.get(prefix, "this item")

    # Never rewrite URLs (a payment link URL ends in its lnk_ id and must stay clickable).
    out = re.sub(rf"(?<![/\w])`?((?:{_ID_PREFIXES})_[a-z0-9]+)`?", _bare, out, flags=re.IGNORECASE)
    return plain_language(out)


_DOC_ID = r"(?:CON|SPEC|ADR|PRD|ATR|DAT|GOV)-\d{3}"


def plain_language(text: str) -> str:
    """Drop internal doc IDs (CON-002, SPEC-004 …) from visible answers; keep the section names."""
    # One level of nested parentheses: "(1. Weekly Budget Rule ($500.00 / Week))" keeps its closing ")".
    out = re.sub(
        rf"`{_DOC_ID}`\s*\(((?:[^()]|\([^()]*\))*)\)", r"“\1”", text
    )  # "`CON-002` (Payment Links)" -> “Payment Links”
    out = re.sub(rf"\s*\(\s*`?{_DOC_ID}`?\s*\)", "", out)  # "policy (`CON-002`)" -> "policy"
    out = re.sub(rf"\s*\bper\s+`?{_DOC_ID}`?", "", out)  # "per CON-001" -> ""
    out = re.sub(rf"`?{_DOC_ID}`?", "AltPay policy", out)
    # Deduplicated after the translation: "CON-002, SPEC-004" is one source, not "AltPay policy, AltPay policy" (UX-31).
    return re.sub(r"AltPay policy(?:\s*(?:,|\band\b|\be\b)\s*AltPay policy)+", "AltPay policy", out)


# ---------------------------------------------------------------------------
# Portuguese answers for the seven brief questions (same gold payloads as English)
# ---------------------------------------------------------------------------
def pt_read_answer(tool_name: str, tctx: "ToolContext", payload: dict[str, Any]) -> str | None:
    ctx = tctx.ctx
    name = ctx.customer_360["name"]
    cur = ctx.customer_360["currency"]
    if tool_name == "get_gold_customer_balance_and_invoices":
        from src.copilot.tools.read_tools import prose_invoices

        named, more = prose_invoices(payload["open_invoices"])
        lines = [
            f"- **{i['number']}**: **{i['effective_outstanding']}** (vence `{i['due_date']}`, "
            + (
                f"**{i['days_past_due']} dias em atraso**, faixa `{i['aging_bucket']}`"
                if i["is_overdue"]
                else "em dia — ainda não venceu"
            )
            + ")"
            for i in named
        ]
        if more:
            lines.append(
                f"- … e mais **{more}** fatura(s) em aberto: veja a tabela abaixo (as mais atrasadas primeiro)."
            )
        return (
            f"**{name}** deve hoje **{payload['effective_outstanding']}** no total, em {len(payload['open_invoices'])} "
            f"fatura(s) em aberto; desse valor, **{payload['effective_overdue']}** está **vencido** "
            f"({len(ctx.overdue_invoices)} fatura(s)) na data-base `{ctx.as_of_date}`:\n"
            + ("\n".join(lines) if lines else "Nenhuma fatura em aberto.")
        )
    if tool_name == "get_gold_oldest_overdue_invoice":
        o = payload["oldest_overdue_invoice"]
        if not o:
            return f"**{name}** não tem faturas vencidas (saldo em aberto: **{fmt_money(ctx.effective_outstanding_cents, cur)}**)."
        return (
            f"A fatura vencida mais antiga de **{name}** é a **{o['number']}**, com vencimento em **{o['due_date']}** "
            f"(**{o['days_past_due']} dias de atraso** na data-base `{ctx.as_of_date}`), saldo em aberto de "
            f"**{o['effective_outstanding']}** (faixa `{o['aging_bucket']}`)."
        )
    if tool_name == "get_gold_bank_settlements":
        start, end = payload["window"].split("..")
        pays = payload["payments"]
        lines = []
        for p in pays:
            gross = fmt_money(p["gross_payment_cents"], cur)
            if p["is_settled_in_bank"]:
                lines.append(
                    f"- {p['invoice_number']} (pago em {p['paid_at']}): **{gross}** bruto -> repasse em {p['payout_date']} "
                    f"menos {fmt_money(p['fees_cents'], cur)} de taxas = **{fmt_money(p['net_settled_cents'], cur)} líquido**"
                )
            else:
                lines.append(
                    f"- {p['invoice_number']} (pago em {p['paid_at']}): **{gross}** bruto -> **ainda não caiu** no banco"
                )
        settled = sum(1 for p in pays if p["is_settled_in_bank"])
        return (
            f"No período `{start}` a `{end}`, **{name}** pagou **{fmt_money(payload['paid_last_30_days_cents'], cur)}** "
            f"em {len(pays)} pagamento(s); desse total, **{fmt_money(payload['settled_net_last_30_days_cents'], cur)}** "
            f"líquido já caiu no banco da Quellbrook ({settled} liquidado(s), {len(pays) - settled} aguardando repasse):\n"
            + ("\n".join(lines) if lines else "Nenhum pagamento no período.")
        )
    if tool_name == "get_customer_contacts_and_touch_history":
        touches = ctx.oltp_snapshot["touch_events"]
        if not touches:
            return f"Ainda não há contatos registrados com **{name}**."
        status_pt = {
            "delivered": "entregue",
            "bounced": "devolvido (bounce)",
            "answered": "atendida",
            "voicemail": "caixa postal",
            "no_answer": "não atendida",
        }
        lines = [
            f"- `{t['occurred_at_utc'][:10]}` {_MECHANISM_PT.get(t['mechanism'], 'Contato')}{' _(sintético, semeado)_' if t.get('is_historical') else ''}: {status_pt.get(t['status'], 'registrado')}, {_OUTCOME_PT.get(t['outcome'], 'resultado registrado')} — {t['summary']}"
            for t in touches[-10:]
        ]
        responded = [t for t in touches if t["outcome"] not in {"none", "ignored"}]
        return (
            f"Histórico de contato com **{name}**: **{len(touches)}** toque(s) registrados "
            f"(**{ctx.oltp_snapshot['manual_touches_this_week']}/2** toques manuais nesta semana). "
            + (
                "Eles ainda **não responderam** a nenhum envio."
                if not responded
                else f"Houve **{len(responded)}** resposta(s)."
            )
            + "\n"
            + "\n".join(lines)
        )
    return None


# Plain Portuguese for touch mechanisms and outcomes (never the enum value, UX-29).
_MECHANISM_PT = {
    "email": "Email",
    "sms": "SMS",
    "outbound_call": "Ligação",
    "invoice_reminder": "Lembrete automático por email",
}
_OUTCOME_PT = {
    "none": "sem resposta",
    "ignored": "sem resposta",
    "replied": "respondeu",
    "promise_to_pay": "prometeu pagar",
    "paid": "pagou pelo link",
    "paid_on_call": "pagou na ligação",
    "dispute": "contestou a fatura",
    "refused": "recusou pagar",
    "complaint": "reclamou",
}


def pt_payment_link_howto(tctx: "ToolContext") -> str:
    ctx = tctx.ctx
    name = ctx.customer_360["name"]
    email = tctx.pick_best_email_contact()
    bounced = [c for c in ctx.contacts if c.get("email_bounced_at")]
    sms = [c for c in ctx.contacts if c["sms_effective_consent"]]
    rec = []
    if email:
        rec.append(f"enviar por **Email (`$0.01`)** para **{email['name']}** (`{email['email']}`)")
    if bounced:
        rec.append(
            "evitar " + ", ".join(f"**{c['name']}** (email devolvido em {c['email_bounced_at']})" for c in bounced)
        )
    if not sms:
        rec.append("lembrar que **nenhum contato tem consentimento de SMS**, então SMS não pode ser usado")
    return (
        "Pela política da AltPay: gerar um **Link de Pagamento** é **grátis ($0.00)**, deve citar uma ou mais faturas "
        "em aberto de um único cliente em **uma moeda**, e o valor tem de ser **exatamente o saldo em aberto** dessas faturas agora. "
        "Criar o link não avisa o cliente: ele só o vê quando você o entrega numa mensagem (**Email `$0.01`**, **SMS `$0.05`** ou "
        "**Mensagem agendada**) ou o menciona numa **Ligação (`$2.00`)** atendida."
        + (f" Para **{name}**, sugiro " + "; ".join(rec) + "." if rec else "")
    )


def pt_draft_answer(pending: dict[str, Any], tctx: "ToolContext") -> str:
    ctx = tctx.ctx
    params = pending.get("params") or {}
    labels = ", ".join(params.get("invoice_numbers") or []) or "a fatura selecionada"
    cur = params.get("currency") or ctx.customer_360["currency"]
    total = int(params.get("amount_cents") or 0)
    channel_pt = {
        "email": "Email (`$0.01`)",
        "sms": "SMS (`$0.05`)",
        "scheduled_sms": "SMS agendado (`$0.05` no envio)",
    }
    if pending.get("tool") == "send_payment_link_reminder":
        action = f"criar um Link de Pagamento grátis de **{fmt_money(total, cur)}** para **{labels}**"
        route = str(params.get("route") or "")
        if route in channel_pt and params.get("contact_name"):
            action += f" e enviá-lo por **{channel_pt[route]}** para **{params['contact_name']}**"
        else:
            action += " (sem canal válido para entrega)"
    else:
        action = f"executar **{pending.get('title', pending.get('tool'))}**"
    warns = "".join(f"\n\n> **Atenção:** {w}" for w in pending.get("warnings") or [])
    hint = (
        "**Aprovar** não basta para um toque que vai gerar reclamação: digite **SEND** para executar, ou **Rejeitar** para cancelar."
        if (params.get("fatigue") or "none") != "none"
        else "Responda **Aprovar** (ou clique em *Approve & execute*) para executar, ou **Rejeitar** para cancelar."
    )
    return (
        f"**Aprovação humana pendente:** pronto para {action}. Custo: **{pending.get('cost_label', '$0.00')}**.{warns}\n\n"
        f"{hint}"
    )


def pt_other_customer(cust_name: str, other_name: str | None = None) -> str:
    """Name the other account as a separate customer (not merged), never its ID or the raw header."""
    if other_name and other_name != cust_name:
        return (
            f"**{other_name}** é um cliente separado, não mesclado com **{cust_name}**. Esta conversa está "
            f"restrita a **{cust_name}**, então não posso consultar nem confirmar dados de outra conta aqui. "
            "Para trabalhar com o outro cliente, troque o cliente ativo pelo seletor (⌘K / Ctrl+K) e pergunte de novo."
        )
    return (
        f"Esta conversa está restrita a **{cust_name}**, então não posso consultar nem confirmar dados de outra "
        "conta aqui. Para trabalhar com outro cliente, troque o cliente ativo pelo seletor (⌘K / Ctrl+K) e "
        "pergunte de novo."
    )
