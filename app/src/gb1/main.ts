import { mount } from 'svelte';
import App from './Instrument.svelte';
import './design/tokens.css';
import './design/components.css';
import './design/groovebox.css';
import './integration.css';

mount(App, { target: document.querySelector('#app')! });
