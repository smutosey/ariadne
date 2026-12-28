import React, { useState } from 'react'
import { createRoot } from 'react-dom/client'
function Group() {
  const [any, setAny] = useState(false)
  const [ru, setRu] = useState(false)
  return <>
    <button id="op" onClick={() => setAny(!any)}>{ru ? (any ? 'ИЛИ' : 'И') : (any ? 'OR' : 'AND')}</button>
    <button id="locale" onClick={() => setRu(!ru)}>EN / RU</button>
  </>
}
createRoot(document.getElementById('editor')!).render(<Group/>)
