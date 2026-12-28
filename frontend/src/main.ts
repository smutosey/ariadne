import { mount } from 'svelte'
import '@fontsource-variable/inter'
import './app.css'
import App from './App.svelte'
import Workspace from './Workspace.svelte'

const workspace = /^\/workspace\/?$/.test(location.pathname)
mount(workspace ? Workspace : App, { target: document.getElementById('app')! })
