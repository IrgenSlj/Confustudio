import { mount } from 'svelte';
import App from './Instrument.svelte';
import './design/tokens.css';
import './design/components.css';
import './integration.css';
import './rack.css';
import './design/pedal-tokens.css';
import './pedal.css';

mount(App, { target: document.querySelector('#app')! });
