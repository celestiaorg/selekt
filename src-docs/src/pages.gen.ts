// deno-fmt-ignore-file
// biome-ignore format: generated types do not need formatting
// prettier-ignore
import type { PathsForPages } from 'waku/router'

// prettier-ignore
type Page =
  | { path: '/ai/actions'; render: 'static' }
  | { path: '/ai/assistant'; render: 'static' }
  | { path: '/ai/editor'; render: 'static' }
  | { path: '/ai/providers'; render: 'static' }
  | { path: '/ai/reports'; render: 'static' }
  | { path: '/getting-started/connect'; render: 'static' }
  | { path: '/getting-started/install'; render: 'static' }
  | { path: '/guides/browse'; render: 'static' }
  | { path: '/guides/data'; render: 'static' }
  | { path: '/guides/editor'; render: 'static' }
  | { path: '/guides/history'; render: 'static' }
  | { path: '/guides/tools'; render: 'static' }
  | { path: '/'; render: 'static' }
  | { path: '/reference/settings'; render: 'static' }
  | { path: '/reference/shortcuts'; render: 'static' }
  | { path: '/reference/troubleshooting'; render: 'static' }

// prettier-ignore
declare module 'waku/router' {
  interface RouteConfig {
    paths: PathsForPages<Page>
  }
  interface CreatePagesConfig {
    pages: Page
  }
}
