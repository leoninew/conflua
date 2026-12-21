import { defineConfig } from 'vitepress'

const zhSidebar = [
  {
    text: '认识 Conflua',
    items: [
      { text: '概览与全景架构', link: '/' },
      { text: '核心概念与术语', link: '/overview/concepts.html' },
    ],
  },
  {
    text: '快速上手',
    items: [
      { text: '下载与安装', link: '/getting-started/install.html' },
      { text: '准备智能体与插件同步', link: '/getting-started/agents.html' },
      { text: '5 分钟组建第一个 Agent Team', link: '/guide/quickstart.html' },
    ],
  },
  {
    text: 'Agent Team 协作',
    items: [
      { text: '项目、频道与 Worktree 隔离', link: '/collaboration/projects-channels.html' },
      { text: '成员、分组与会话管理', link: '/collaboration/members-sessions.html' },
      { text: '消息、投递队列、活动与自动朗读', link: '/collaboration/messages-terminal.html' },
      { text: '频道任务与依赖图（DAG）', link: '/collaboration/tasks.html' },
      { text: '使用 /lead 与 /specflow 统筹团队', link: '/collaboration/skills-workflows.html' },
    ],
  },
  {
    text: '多端互联与远程控制',
    items: [
      { text: '多 PC 互联与远端控制', link: '/multi-device/multi-pc.html' },
      { text: '手机端（Android App 与 PWA）', link: '/multi-device/mobile.html' },
      { text: '局域网、网关与设备安全', link: '/multi-device/networking-security.html' },
      { text: '自建 Go Gate 网关', link: '/multi-device/self-host-gate.html' },
    ],
  },
  {
    text: '设置与参考',
    items: [
      { text: '设置、应用内更新与数据目录', link: '/reference/settings-updates.html' },
      { text: 'CLI 命令总览', link: '/reference/cli.html' },
      { text: 'MCP 工具与插件布局', link: '/reference/mcp.html' },
      { text: '常见问题与排障', link: '/reference/troubleshooting.html' },
    ],
  },
]

const enSidebar = [
  {
    text: 'Overview',
    items: [
      { text: 'Overview & Architecture', link: '/en/' },
      { text: 'Core Concepts & Terminology', link: '/en/overview/concepts.html' },
    ],
  },
  {
    text: 'Getting Started',
    items: [
      { text: 'Download & Install', link: '/en/getting-started/install.html' },
      { text: 'Prepare Agents & Plugin Sync', link: '/en/getting-started/agents.html' },
      { text: '5-Minute First Agent Team', link: '/en/guide/quickstart.html' },
    ],
  },
  {
    text: 'Agent Team Collaboration',
    items: [
      { text: 'Projects, Channels & Worktrees', link: '/en/collaboration/projects-channels.html' },
      { text: 'Members, Groups & Sessions', link: '/en/collaboration/members-sessions.html' },
      { text: 'Messages, Queue, Activity & Read Aloud', link: '/en/collaboration/messages-terminal.html' },
      { text: 'Channel Tasks & Dependency Graph', link: '/en/collaboration/tasks.html' },
      { text: 'Orchestrating with /lead & /specflow', link: '/en/collaboration/skills-workflows.html' },
    ],
  },
  {
    text: 'Multi-PC & Remote Access',
    items: [
      { text: 'Multi-PC Interconnection & Control', link: '/en/multi-device/multi-pc.html' },
      { text: 'Mobile (Android App & PWA)', link: '/en/multi-device/mobile.html' },
      { text: 'LAN, GATE & Device Security', link: '/en/multi-device/networking-security.html' },
      { text: 'Self-Hosting Go Gate', link: '/en/multi-device/self-host-gate.html' },
    ],
  },
  {
    text: 'Settings & Reference',
    items: [
      { text: 'Settings, Updates & Storage', link: '/en/reference/settings-updates.html' },
      { text: 'CLI Reference', link: '/en/reference/cli.html' },
      { text: 'MCP Tools & Plugin Layout', link: '/en/reference/mcp.html' },
      { text: 'Troubleshooting', link: '/en/reference/troubleshooting.html' },
    ],
  },
]

function resolveVitePressBase(): string {
  const raw = (process.env.VITEPRESS_BASE || '/conflua/').trim()
  if (!raw || raw === '/') {
    return '/'
  }
  const withLeading = raw.startsWith('/') ? raw : `/${raw}`
  return withLeading.endsWith('/') ? withLeading : `${withLeading}/`
}

export default defineConfig({
  base: resolveVitePressBase(),
  srcDir: 'content',
  cleanUrls: false,
  ignoreDeadLinks: false,
  markdown: {
    config(md) {
      const fence = md.renderer.rules.fence?.bind(md.renderer.rules)
      md.renderer.rules.fence = (tokens, idx, options, env, self) => {
        const token = tokens[idx]
        if (token.info.trim() === 'mermaid') {
          return `<ClientOnly><MermaidDiagram code="${encodeURIComponent(token.content)}" /></ClientOnly>`
        }
        return fence ? fence(tokens, idx, options, env, self) : self.renderToken(tokens, idx, options)
      }
    },
  },
  vite: {
    publicDir: false,
    optimizeDeps: {
      include: ['mermaid'],
    },
  },
  themeConfig: {
    socialLinks: [{ icon: 'github', link: 'https://github.com/leoninew/conflua' }],
  },
  locales: {
    root: {
      label: '简体中文',
      lang: 'zh-CN',
      title: 'Conflua 使用手册',
      description: '多 PC 互联、全端覆盖的 Agent Team 协作工作台使用手册与参考',
      themeConfig: {
        nav: [
          { text: '首页', link: '/' },
          { text: '快速上手', link: '/guide/quickstart.html' },
          { text: '多端互联', link: '/multi-device/multi-pc.html' },
          { text: '参考', link: '/reference/cli.html' },
        ],
        sidebar: zhSidebar,
        outline: { label: '本页目录' },
        docFooter: { prev: '上一页', next: '下一页' },
        returnToTopLabel: '返回顶部',
        sidebarMenuLabel: '目录',
        darkModeSwitchLabel: '外观',
        langMenuLabel: '切换语言',
      },
    },
    en: {
      label: 'English',
      lang: 'en-US',
      link: '/en/',
      title: 'Conflua Docs',
      description: 'User guide and reference for Conflua, a multi-PC, cross-platform Agent Team workspace',
      themeConfig: {
        nav: [
          { text: 'Home', link: '/en/' },
          { text: 'Quick Start', link: '/en/guide/quickstart.html' },
          { text: 'Multi-PC & Mobile', link: '/en/multi-device/multi-pc.html' },
          { text: 'Reference', link: '/en/reference/cli.html' },
        ],
        sidebar: enSidebar,
        outline: { label: 'On this page' },
        docFooter: { prev: 'Previous', next: 'Next' },
      },
    },
  },
})
