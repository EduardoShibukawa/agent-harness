"""pt-BR training examples (hand-written content + templates of the guide's pt-BR forms). Used by gen_train.py.

Forms (Brazilian Portuguese): imperative, "por favor", "você pode / pode / consegue / poderia", "quero que
você", "preciso que você", "vamos", "bora" = request (draft); "podemos / devemos / devo / posso / a gente pode / dá pra /
será que dá pra / que tal / e se a gente / vale" + elliptical = proposal (preview); a rule constraint = policy.
No LLM was used: every phrase is written here by hand or produced by these templates.
"""

from __future__ import annotations

# topic -> [(infinitive VP, formal imperative VP (= present subjunctive, for "quero que você …"), informal imperative VP)]
V = {
    "reminder": [
        ("mandar um lembrete para eles", "mande um lembrete para eles", "manda um lembrete pra eles"),
        ("cobrar eles pela fatura vencida", "cobre eles pela fatura vencida", "cobra eles pela fatura vencida"),
        (
            "enviar um lembrete de pagamento da QL-01702",
            "envie um lembrete de pagamento da QL-01702",
            "envia um lembrete de pagamento da QL-01702",
        ),
        ("lembrar eles do saldo vencido", "lembre eles do saldo vencido", "lembra eles do saldo vencido"),
        (
            "dar um toque neles sobre a fatura mais antiga",
            "dê um toque neles sobre a fatura mais antiga",
            "dá um toque neles sobre a fatura mais antiga",
        ),
        ("mandar uma cobrança amigável", "mande uma cobrança amigável", "manda uma cobrança amigável"),
        ("reforçar a cobrança da QL-01867", "reforce a cobrança da QL-01867", "reforça a cobrança da QL-01867"),
    ],
    "link": [
        ("mandar o link de pagamento", "mande o link de pagamento", "manda o link de pagamento"),
        (
            "enviar um link para eles pagarem online",
            "envie um link para eles pagarem online",
            "envia um link pra eles pagarem online",
        ),
        (
            "mandar o link de pagamento da fatura mais antiga",
            "mande o link de pagamento da fatura mais antiga",
            "manda o link da fatura mais antiga",
        ),
        (
            "gerar um link de pagamento para todas as vencidas",
            "gere um link de pagamento para todas as vencidas",
            "gera um link de pagamento pra todas as vencidas",
        ),
        ("reenviar o link de pagamento", "reenvie o link de pagamento", "reenvia o link de pagamento"),
        (
            "mandar o link de checkout para a Dana",
            "mande o link de checkout para a Dana",
            "manda o link de checkout pra Dana",
        ),
    ],
    "sms": [
        ("mandar um SMS para eles", "mande um SMS para eles", "manda um SMS pra eles"),
        ("enviar uma mensagem de texto", "envie uma mensagem de texto", "envia uma mensagem de texto"),
        (
            "mandar uma mensagem no celular deles",
            "mande uma mensagem no celular deles",
            "manda uma mensagem no celular deles",
        ),
        (
            "mandar SMS para a Nerys sobre o saldo",
            "mande SMS para a Nerys sobre o saldo",
            "manda SMS pra Nerys sobre o saldo",
        ),
        ("disparar um SMS de cobrança", "dispare um SMS de cobrança", "dispara um SMS de cobrança"),
    ],
    "email": [
        ("mandar um email para eles", "mande um email para eles", "manda um email pra eles"),
        (
            "enviar um e-mail para o contato financeiro",
            "envie um e-mail para o contato financeiro",
            "envia um e-mail pro contato financeiro",
        ),
        (
            "escrever um email para a Dana sobre a fatura",
            "escreva um email para a Dana sobre a fatura",
            "escreve um email pra Dana sobre a fatura",
        ),
        (
            "mandar um e-mail sobre o saldo vencido",
            "mande um e-mail sobre o saldo vencido",
            "manda um e-mail sobre o saldo vencido",
        ),
    ],
    "schedule": [
        (
            "mudar o cronograma de lembretes para firme",
            "mude o cronograma de lembretes para firme",
            "muda o cronograma de lembretes pra firme",
        ),
        ("colocar eles na cadência gentil", "coloque eles na cadência gentil", "coloca eles na cadência gentil"),
        ("desligar os lembretes automáticos", "desligue os lembretes automáticos", "desliga os lembretes automáticos"),
        ("pausar a régua de cobrança", "pause a régua de cobrança", "pausa a régua de cobrança"),
        (
            "passar eles para o cronograma padrão",
            "passe eles para o cronograma padrão",
            "passa eles pro cronograma padrão",
        ),
        ("deixar os lembretes mais firmes", "deixe os lembretes mais firmes", "deixa os lembretes mais firmes"),
        ("trocar a cadência para standard", "troque a cadência para standard", "troca a cadência pra standard"),
    ],
    "scheduled_msg": [
        ("agendar um email para amanhã", "agende um email para amanhã", "agenda um email pra amanhã"),
        (
            "programar um SMS para segunda às 9h",
            "programe um SMS para segunda às 9h",
            "programa um SMS pra segunda às 9h",
        ),
        (
            "agendar um lembrete para sexta de manhã",
            "agende um lembrete para sexta de manhã",
            "agenda um lembrete pra sexta de manhã",
        ),
        ("mandar um email amanhã às 10h", "mande um email amanhã às 10h", "manda um email amanhã às 10h"),
        (
            "deixar uma mensagem programada para a semana que vem",
            "deixe uma mensagem programada para a semana que vem",
            "deixa uma mensagem programada pra semana que vem",
        ),
        ("agendar um SMS para quinta à tarde", "agende um SMS para quinta à tarde", "agenda um SMS pra quinta à tarde"),
    ],
    "call": [
        ("ligar para eles", "ligue para eles", "liga pra eles"),
        (
            "telefonar para o contato financeiro",
            "telefone para o contato financeiro",
            "telefona pro contato financeiro",
        ),
        ("fazer uma ligação para a Nerys", "faça uma ligação para a Nerys", "faz uma ligação pra Nerys"),
        ("dar uma ligada para eles", "dê uma ligada para eles", "dá uma ligada neles"),
        ("agendar uma ligação para amanhã", "agende uma ligação para amanhã", "agenda uma ligação pra amanhã"),
        ("ligar para a Dana sobre a QL-01702", "ligue para a Dana sobre a QL-01702", "liga pra Dana sobre a QL-01702"),
    ],
    "plan": [
        ("propor um parcelamento", "proponha um parcelamento", "propõe um parcelamento"),
        ("oferecer um plano de pagamento", "ofereça um plano de pagamento", "oferece um plano de pagamento"),
        ("parcelar o saldo em 3 vezes", "parcele o saldo em 3 vezes", "parcela o saldo em 3 vezes"),
        (
            "dividir a QL-01702 em duas parcelas",
            "divida a QL-01702 em duas parcelas",
            "divide a QL-01702 em duas parcelas",
        ),
        (
            "montar um plano de pagamento para as vencidas",
            "monte um plano de pagamento para as vencidas",
            "monta um plano de pagamento pras vencidas",
        ),
        (
            "mandar um plano de pagamento para eles",
            "mande um plano de pagamento para eles",
            "manda um plano de pagamento pra eles",
        ),
    ],
    "autopay": [
        ("oferecer Auto-Pay", "ofereça Auto-Pay", "oferece Auto-Pay"),
        (
            "inscrever eles no débito automático",
            "inscreva eles no débito automático",
            "inscreve eles no débito automático",
        ),
        (
            "ativar o pagamento automático para eles",
            "ative o pagamento automático para eles",
            "ativa o pagamento automático pra eles",
        ),
        ("mandar a oferta de Auto-Pay", "mande a oferta de Auto-Pay", "manda a oferta de Auto-Pay"),
        ("colocar eles no débito automático", "coloque eles no débito automático", "coloca eles no débito automático"),
    ],
}
N = {
    "reminder": ["um lembrete", "os lembretes de pagamento", "as cobranças por email"],
    "link": ["um link de pagamento", "os links de pagamento", "o link de checkout"],
    "sms": ["um SMS", "os SMS", "as mensagens de texto"],
    "email": ["um email", "os e-mails", "o email de cobrança"],
    "schedule": ["o cronograma de lembretes", "a cadência firme", "a régua de cobrança", "o cronograma gentil"],
    "scheduled_msg": ["as mensagens agendadas", "um email agendado", "o agendamento de mensagens"],
    "call": ["uma ligação", "as ligações", "as chamadas de cobrança"],
    "plan": ["um parcelamento", "os planos de pagamento", "o parcelamento"],
    "autopay": ["o Auto-Pay", "o débito automático", "o pagamento automático"],
}
P = {
    "reminder": ["mandar um lembrete", "cobrar eles"],
    "link": ["mandar um link de pagamento", "gerar um link"],
    "sms": ["mandar SMS", "mandar mensagem de texto"],
    "email": ["mandar email", "mandar e-mail para eles"],
    "schedule": ["mudar o cronograma de lembretes", "desligar os lembretes"],
    "scheduled_msg": ["agendar um email", "programar um SMS"],
    "call": ["ligar para eles", "telefonar para o cliente"],
    "plan": ["oferecer parcelamento", "propor um plano de pagamento"],
    "autopay": ["oferecer Auto-Pay", "ativar o débito automático"],
}

REQ = [
    "{I}",
    "{I} agora",
    "{I}, por favor",
    "por favor, {i}",
    "{J}",
    "{J} hoje",
    "ok, {j}",
    "beleza, {j}",
    "você pode {f}?",
    "você consegue {f}?",
    "você consegue {f} hoje?",
    "você poderia {f}?",
    "você poderia {f} pra mim?",
    "quero que você {i}",
    "preciso que você {i}",
    "vamos {f}",
    "bora {f}",
    "você pode {f}, por favor?",
    "{J}, valeu",
    "vc pode {f}?",
    "por favor, você pode {f}?",
]
ASK = [
    "podemos {f}?",
    "a gente pode {f}?",
    "devemos {f}?",
    "devo {f}?",
    "posso {f}?",
    "dá pra {f}?",
    "dá para {f} hoje?",
    "será que dá pra {f}?",
    "será que devemos {f}?",
    "que tal {f}?",
    "e se a gente {f}?",
    "vale {f}?",
    "devemos {f} agora?",
    "posso {f} hoje?",
    "a gente deveria {f}?",
    "seria o caso de {f}?",
    # Q7 rule 2b: a bare modal without a subject ("Pode …?") is a proposal (preview), never a request
    "pode {f}?",
    "consegue {f} hoje?",
    "poderia {f}?",
    "pode {f}, por favor?",
]
ELLIPTIC = [
    "e {n}?",
    "e {n} da mais antiga?",
    "que tal {n} para eles?",
    "{N} para eles?",
    "talvez {n}?",
    "e {n} também?",
]
POL_N = [
    "quanto custa {n}?",
    "qual o custo para {n}?",
    "quais são as regras para {n}?",
    "como funciona {n}?",
    "qual é a política para {n}?",
    "tem limite para {n}?",
    "me explica {n}",
    "me fala sobre {n}",
    "me explica como funciona {n}",
    "{N}: quais as regras?",
    "existe alguma restrição para {n}?",
    "{N}?",
]
POL_V = [
    "com que frequência podemos {f}?",
    "posso {f} às 21h?",
    "podemos {f} no domingo?",
    "posso {f} sem consentimento?",
    "precisa de consentimento para {f}?",
    "quando posso {f}?",
    "o que acontece se eu {f}?",
    "como faço para {f}?",
    "é permitido {f} no fim de semana?",
    "a que horas podemos {f}?",
    "quanto custa {f}?",
    "quantas vezes por semana dá pra {f}?",
    "pode {f} depois das 20h?",
    "é proibido {f} de madrugada?",
    "dá pra {f} num feriado?",
    "posso {f} se eles pediram opt-out?",
    "o que eu preciso para {f}?",
]

TERSE = {
    "reminder": [
        "Cobra eles",
        "Lembrete na mais antiga",
        "Manda o lembrete",
        "Cobra a QL-01702",
        "Mais um lembrete, por favor",
    ],
    "link": ["Manda o link", "Link de pagamento da QL-01867", "Reenvia o link", "Link pra eles pagarem"],
    "sms": ["SMS pra eles", "Manda um SMS", "Mensagem pra Nerys"],
    "email": ["Email pra eles", "Manda um email", "Email pra Dana"],
    "schedule": [
        "Passa pro firme",
        "Lembretes no firme",
        "Desliga os lembretes",
        "Régua gentil pra eles",
        "Pausa a régua",
    ],
    "scheduled_msg": ["Email amanhã às 9h", "SMS segunda de manhã", "Agenda pra sexta"],
    "call": ["Liga pra eles", "Telefona pra Nerys", "Liga agora", "Dá uma ligada"],
    "plan": ["Parcela em 3", "Plano de pagamento, por favor", "Parcelamento pras vencidas"],
    "autopay": ["Débito automático pra eles", "Ativa o Auto-Pay", "Oferece o Auto-Pay"],
}
ASK_HAND = {
    "reminder": ["E um lembrete da mais antiga?", "Um lembrete, talvez?", "Cobramos eles hoje?"],
    "link": ["E o link da QL-01867?", "Mando o link pra eles?"],
    "sms": ["Que tal um SMS?", "Mando SMS?"],
    "email": ["Um email, talvez?", "Mando um email?"],
    "schedule": ["Passamos pro firme?", "Colocamos eles no gentil?"],
    "scheduled_msg": ["Agendo pra amanhã?", "Email amanhã de manhã?"],
    "call": ["Ligo pra eles?", "Uma ligação, talvez?"],
    "plan": ["Ofereço um parcelamento?", "Parcelamento pra eles?"],
    "autopay": ["E o débito automático?", "Auto-Pay pra eles?"],
}
MISC = [
    "Qual é o orçamento semanal?",
    "Quantos toques antes de uma reclamação?",
    "O que conta como um toque?",
    "Como funciona o churn?",
    "O que acontece depois de duas reclamações?",
    "Quanto sobrou do orçamento essa semana?",
    "Quando o orçamento reinicia?",
    "Quais são as taxas da AltPay?",
    "Como é cobrado o tempo de modelo?",
    "Qual a regra de reclamação?",
    "Me explica a política de churn",
    "Qual é a taxa de câmbio?",
    "Como se calcula os dias de atraso?",
    "Quais são as faixas de aging?",
    "O que conta como vencido?",
    "O orçamento é por cliente ou geral?",
    "O que acontece quando o orçamento acaba?",
    "Quanto custa o tempo de modelo?",
    "É normal essas taxas da AltPay?",
]
READ = {
    "read:balance": [
        "Qual o saldo em aberto?",
        "Quanto está vencido no total?",
        "Mostra as faturas em aberto",
        "Quais faturas estão vencidas?",
        "Lista as faturas vencidas",
        "Qual o saldo devedor deles?",
        "Quanto falta eles pagarem?",
        "Me mostra o aging",
        "O que tem na faixa de 31 a 60 dias?",
        "Quantas faturas estão atrasadas?",
        "Resumo da conta, por favor",
        "A QL-01878 já venceu?",
        "Quando vence a QL-01878?",
        "Saldo?",
        "Total em aberto em CAD?",
    ],
    "read:oldest": [
        "Qual fatura está vencida há mais tempo?",
        "Quantos dias de atraso tem a mais antiga?",
        "Fatura mais antiga?",
        "Mostra a fatura mais atrasada",
        "Qual a fatura mais velha em aberto?",
        "Desde quando a mais antiga está vencida?",
        "Qual delas é a mais antiga?",
        "Dias de atraso da mais antiga?",
        "Qual fatura deveria ser paga primeiro pela idade?",
        "Qual o valor da mais antiga?",
        "A mais antiga é de quando?",
        "Qual a fatura com maior atraso?",
        "Quanto tempo a mais antiga tem de atraso?",
        "Qual é a mais atrasada?",
        "Me mostra a vencida mais antiga",
    ],
    "read:settlements": [
        "Quanto já caiu no banco?",
        "Mostra os pagamentos recentes",
        "O último pagamento já compensou?",
        "Quais taxas descontaram dos repasses?",
        "Quanto eles pagaram no mês passado?",
        "Quando foi o último pagamento deles?",
        "Mostra os repasses",
        "Teve algum pagamento essa semana?",
        "Quais repasses estão pendentes?",
        "Valor líquido liquidado?",
        "O dinheiro já entrou?",
        "Quanto recebemos deles?",
        "O que eles pagaram este mês?",
        "Algum repasse ontem?",
        "Mostra repasses e taxas",
    ],
    "read:history": [
        "Quais contatos já fizemos com eles?",
        "Eles responderam o último email?",
        "Quantas vezes falamos com eles essa semana?",
        "Mostra o histórico de contatos",
        "Quando foi a última ligação?",
        "A Nerys respondeu?",
        "Já mandamos SMS para eles antes?",
        "Lista os lembretes já enviados",
        "Com quem a gente falou lá?",
        "Eles atenderam a ligação?",
        "Quando foi o último lembrete?",
        "Mandamos email esse mês?",
        "O SMS foi entregue?",
        "Quantos toques essa semana?",
        "Qual foi a última resposta deles?",
    ],
}
JUDG = [
    "Esse cliente é um risco?",
    "O que você recomenda?",
    "O que você faria?",
    "Vale a pena escalar?",
    "Eles costumam pagar atrasado?",
    "Qual a melhor jogada aqui?",
    "Estamos sendo muito brandos com eles?",
    "É cedo demais para ligar?",
    "Um parcelamento faz sentido para eles?",
    "Eles vão pagar?",
    "Devo me preocupar?",
    "O que está acontecendo com essa conta?",
    "Vale a pena mandar outro lembrete?",
    "Isso é grave?",
    "O firme não é agressivo demais pra eles?",
]
COMPARE = [
    ("ligar", "mandar email"),
    ("mandar SMS", "ligar"),
    ("mandar um lembrete", "oferecer parcelamento"),
    ("oferecer Auto-Pay", "propor um plano"),
    ("ir pro firme", "ficar no gentil"),
    ("mandar o link", "ligar"),
]
CLARIFY = [
    "sim",
    "não",
    "ok",
    "hmm",
    "pode ser",
    "sim, mas amanhã",
    "talvez",
    "cancela",
    "aprovo",
    "confirmo",
    "beleza",
    "o outro",
    "hein?",
    "e aí?",
    "depois",
    "agora não",
    "isso",
    "manda ver",
    "rejeito",
    "tá bom",
]
CHAT = [
    "Oi",
    "Olá",
    "Boa tarde",
    "Boa noite",
    "Valeu!",
    "Obrigada!",
    "Muito obrigado",
    "E aí, tudo certo?",
    "Tchau",
    "Até mais",
    "Opa!",
    "Bom dia, tudo bem?",
    "Brigado",
    "Valeu, até amanhã",
    "Oi, bom dia!",
]


def build(add, fill, sample, cap):
    """add(phrase, mode, topic, act, source, group, signal='', lang='en'); fill(template, **slots)."""
    for topic in V:
        vs, ns, ps = V[topic], N[topic], P[topic]
        for i, t in enumerate(sample(REQ, 30)):
            f, imp, inf = vs[i % len(vs)]
            add(
                fill(t, f=f, i=imp, I=cap(imp), j=inf, J=cap(inf)),
                "draft",
                topic,
                "request",
                "pt-request",
                f"pt:{topic}:v{i % len(vs)}",
                lang="pt",
            )
        for i, t in enumerate(sample(ASK, 26)):
            f, _, _ = vs[i % len(vs)]
            add(fill(t, f=f), "preview", topic, "ask", "pt-ask", f"pt:{topic}:v{i % len(vs)}", lang="pt")
        for i, t in enumerate(sample(ELLIPTIC, 5)):
            n = ns[i % len(ns)]
            add(fill(t, n=n, N=cap(n)), "preview", topic, "ask", "pt-elliptic", f"pt:{topic}:n{i % len(ns)}", lang="pt")
        for i, t in enumerate(sample(POL_N, 12)):
            n = ns[i % len(ns)]
            add(
                fill(t, n=n, N=cap(n)),
                "policy",
                topic,
                "question",
                "pt-policy",
                f"pt:{topic}:n{i % len(ns)}",
                lang="pt",
            )
        for i, t in enumerate(sample(POL_V, 14)):
            f = ps[i % len(ps)]
            add(fill(t, f=f), "policy", topic, "question", "pt-policy", f"pt:{topic}:p{i % len(ps)}", lang="pt")
        for i, t in enumerate(sample(REQ, 4)):
            f, imp, inf = vs[i % len(vs)]
            add(
                fill(t, f=f, i=imp, I=cap(imp), j=inf, J=cap(inf)),
                "draft",
                topic,
                "request",
                "pt-pending",
                f"pt:{topic}:v{i % len(vs)}",
                "pending",
                lang="pt",
            )
        for i, t in enumerate(sample(ASK, 4)):
            f, _, _ = vs[i % len(vs)]
            add(fill(t, f=f), "policy", topic, "ask", "pt-pending", f"pt:{topic}:v{i % len(vs)}", "pending", lang="pt")
    for topic, ps in TERSE.items():
        for p in ps:
            add(p, "draft", topic, "request", "pt-hand-terse", p, lang="pt")
    for topic, ps in ASK_HAND.items():
        for p in ps:
            add(p, "preview", topic, "ask", "pt-hand-ask", p, lang="pt")
    for p in MISC:
        add(p, "policy", "policy_misc", "question", "pt-hand-misc", p, lang="pt")
    for lab, ps in READ.items():
        for p in ps:
            add(p, "read", lab, "-", "pt-hand-read", p, lang="pt")
    for p in JUDG:
        add(p, "judgment", "judgment", "-", "pt-hand-judgment", p, lang="pt")
    for a, b in COMPARE:
        for t in ["Devo {a} ou {b}?", "É melhor {a} ou {b}?", "{A} ou {b}?"]:
            add(t.format(a=a, b=b, A=cap(a)), "judgment", "judgment", "-", "pt-compare", f"pt:cmp:{a}|{b}", lang="pt")
    for p in CLARIFY:
        add(p, "clarify", "none", "-", "pt-hand-clarify", p, lang="pt")
    for p in CHAT:
        add(p, "small_talk", "chat", "-", "pt-hand-chat", p, lang="pt")
