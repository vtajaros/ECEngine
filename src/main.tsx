// Must be the very first import so window.electron is mounted synchronously
// before App and module-level hooks (like useTTS) evaluate.
import { hydrateElectronLocalStorage } from './lib/tauriBridge'

import React from 'react'
import ReactDOM from 'react-dom/client'
import './styles/globals.css'
import './styles/theme.css'
import './styles/animations.css'

async function bootstrap() {
  await hydrateElectronLocalStorage()
  const { default: App } = await import('./App')
  const root = document.getElementById('root')!
  ReactDOM.createRoot(root).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>
  )
}

bootstrap()
