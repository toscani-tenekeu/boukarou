import { Router } from '@solidjs/router';
import { render } from 'solid-js/web';
import { App, routes } from './App';
import '@xterm/xterm/css/xterm.css';
import './style.css';

render(() => <Router root={App}>{routes}</Router>, document.getElementById('app')!);
