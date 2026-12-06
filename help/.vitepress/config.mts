import { defineConfig } from 'vitepress'

export default defineConfig({
  lang: 'zh-CN',
  title: 'Conflua 用户帮助',
  description: 'Conflua 协作使用手册与桌面版参考',
  base: '/conflua/',
  srcDir: 'content',
  cleanUrls: false,
  ignoreDeadLinks: false,
  vite: {
    publicDir: false,
  },
  themeConfig: {
    nav: [{ text: '手册首页', link: '/' }],
    sidebar: [
      {
        text: '使用手册',
        items: [
          { text: '架构与概念', link: '/' },
          { text: '快速开始', link: '/guide/quickstart.html' },
          { text: '进阶操作', link: '/guide/advanced.html' },
          { text: '远程访问与移动端', link: '/guide/remote-access.html' },
        ],
      },
      {
        text: '参考',
        items: [
          { text: 'CLI 命令总览', link: '/reference/cli.html' },
          { text: 'MCP 工具总览', link: '/reference/mcp.html' },
          { text: '常见问题', link: '/reference/troubleshooting.html' },
        ],
      },
    ],
  },
})
