// Seed data. Load with <script src="seed.js"></script> BEFORE your app script. Exposes window.SEED.
window.SEED = {
  members: [
    { id: "MS", name: "Mariana Souza", short: "Mariana S.", role: "Tech Lead" },
    { id: "CV", name: "Carlos Vieira", short: "Carlos V.", role: "Dev Senior" },
    { id: "AK", name: "André Kato", short: "André K.", role: "Dev Frontend" },
    { id: "LM", name: "Lucas Martins", short: "Lucas M.", role: "UI/UX" },
    { id: "FR", name: "Fernanda Ribeiro", short: "Fernanda R.", role: "DevOps" }
  ],
  // status: backlog | todo | inprogress | done ; priority: urgent | high | medium | low
  tasks: [
    { id: "KTX-101", title: "Refatoração da autenticação OAuth2", status: "backlog", priority: "low", assignee: "AK", tag: "Backend", points: 3, due: "28 Mar", subDone: 0, subTotal: 4, desc: "Migrar o fluxo de login para OAuth2 com PKCE." },
    { id: "KTX-108", title: "Auditoria de acessibilidade WCAG 2.1", status: "backlog", priority: "low", assignee: null, tag: "A11y", points: 2, due: "02 Abr", subDone: 2, subTotal: 6, desc: "Revisar contraste, foco e navegação por teclado." },
    { id: "KTX-112", title: "Exportação de relatórios em CSV/PDF", status: "backlog", priority: "medium", assignee: "CV", tag: "Feature", points: 5, due: "Q2", subDone: 0, subTotal: 3, desc: "Exportar a visão atual da lista em CSV e PDF." },
    { id: "KTX-115", title: "Integração Webhook Slack/Discord", status: "backlog", priority: "low", assignee: "CV", tag: "API", points: 3, due: "05 Abr", subDone: 0, subTotal: 2, desc: "Disparar eventos de tarefa para webhooks configuráveis." },
    { id: "KTX-089", title: "Redesign do Onboarding de novos usuários", status: "todo", priority: "high", assignee: "MS", tag: "UX/UI", points: 8, due: "Amanhã", subDone: 4, subTotal: 5, desc: "Novo fluxo de boas-vindas em 3 passos." },
    { id: "KTX-094", title: "Implementar busca com debounce e filtros instantâneos", status: "todo", priority: "high", assignee: "AK", tag: "Frontend", points: 5, due: "29 Mar", subDone: 1, subTotal: 4, desc: "Busca global com atalho Cmd+K." },
    { id: "KTX-097", title: "Configuração de cache com Redis", status: "todo", priority: "medium", assignee: "FR", tag: "DevOps", points: 5, due: "30 Mar", subDone: 0, subTotal: 3, desc: "Cache de leitura para listagens de tarefas." },
    { id: "KTX-074", title: "Construção da Visão de Tabela Interativa", status: "inprogress", priority: "urgent", assignee: "MS", tag: "Core", points: 8, due: "24 Mar", subDone: 5, subTotal: 7, desc: "Engine de grid capaz de renderizar mais de 2.000 tarefas a 60fps." },
    { id: "KTX-078", title: "Design System: Tokens de Modo Escuro e Tipografia", status: "inprogress", priority: "high", assignee: "LM", tag: "Design", points: 5, due: "26 Mar", subDone: 8, subTotal: 10, desc: "Consolidar tokens de cor e tipografia." },
    { id: "KTX-082", title: "Otimização de performance de renderização no Canvas", status: "inprogress", priority: "high", assignee: "CV", tag: "Performance", points: 8, due: "27 Mar", subDone: 2, subTotal: 6, desc: "Reduzir tempo de frame no board com muitos cards." },
    { id: "KTX-098", title: "Setup inicial do repositório e CI", status: "done", priority: "medium", assignee: "CV", tag: "Infra", points: 5, due: "18 Mar", subDone: 3, subTotal: 3, desc: "Monorepo, lint e pipeline." },
    { id: "KTX-099", title: "Definição da paleta de cores", status: "done", priority: "high", assignee: "LM", tag: "Design", points: 3, due: "20 Mar", subDone: 2, subTotal: 2, desc: "Paleta Obsidian Kinetic." },
    { id: "KTX-100", title: "Modelagem do banco de dados", status: "done", priority: "medium", assignee: "FR", tag: "Backend", points: 5, due: "19 Mar", subDone: 4, subTotal: 4, desc: "Esquema de tarefas, sprints e usuários." }
  ]
};
