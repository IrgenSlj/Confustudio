// Draws the interface's meshes on the page's canvas (WebGL 2).

import { OUT } from './wire.js';
import { WORDS, fill } from './words.js';

const VERTEX = `#version 300 es
uniform vec2 u_screen;
in vec2 a_pos;
in vec2 a_uv;
in vec4 a_rgba;
out vec2 v_uv;
out vec4 v_rgba;
void main() {
  gl_Position = vec4(2.0 * a_pos.x / u_screen.x - 1.0, 1.0 - 2.0 * a_pos.y / u_screen.y, 0.0, 1.0);
  v_uv = a_uv;
  v_rgba = a_rgba;
}`;

// Colours and textures are premultiplied and stay in gamma space, as the
// canvas is: the blend matches the app's own idea of a mix.
const FRAGMENT = `#version 300 es
precision mediump float;
uniform sampler2D u_texture;
in vec2 v_uv;
in vec4 v_rgba;
out vec4 colour;
void main() {
  colour = v_rgba * texture(u_texture, v_uv);
}`;

/** Draws the app's meshes. A browser may take the GPU context away, as
 * when the tab goes to the background; the painter keeps each texture's
 * pixels and uploads them again when it returns, and `onrestored` asks
 * for a frame, which sends all the geometry. */
export class Painter {
  constructor(canvas) {
    this.canvas = canvas;
    this.shadows = new Map();
    this.draws = new Uint8Array(0);
    this.onrestored = undefined;
    canvas.addEventListener('webglcontextlost', (e) => e.preventDefault());
    canvas.addEventListener('webglcontextrestored', () => {
      this.setup();
      for (const [id, shadow] of this.shadows) this.upload(id, shadow);
      this.onrestored?.();
    });
    this.setup();
  }

  /** Makes the context's program, buffers and textures, new or again. */
  setup() {
    const gl = this.canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, stencil: false, premultipliedAlpha: true, preserveDrawingBuffer: false });
    if (!gl) throw new Error(WORDS.NO_WEBGL);
    this.gl = gl;
    this.program = program(gl, VERTEX, FRAGMENT);
    this.screen = gl.getUniformLocation(this.program, 'u_screen');
    this.textures = new Map();
    this.vao = gl.createVertexArray();
    this.vertices = gl.createBuffer();
    this.indices = gl.createBuffer();
    gl.bindVertexArray(this.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vertices);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indices);
    const attribute = (name, size, type, normalized, offset) => {
      const at = gl.getAttribLocation(this.program, name);
      gl.enableVertexAttribArray(at);
      gl.vertexAttribPointer(at, size, type, normalized, 20, offset);
    };
    attribute('a_pos', 2, gl.FLOAT, false, 0);
    attribute('a_uv', 2, gl.FLOAT, false, 8);
    attribute('a_rgba', 4, gl.UNSIGNED_BYTE, true, 16);
    gl.bindVertexArray(null);
  }

  /** Sets a texture, whole or a patch of it. */
  setTexture(v, at, len) {
    const [id, x, y, w, h, whole, flags] = [0, 4, 8, 12, 16, 20, 24].map((o) => v.getUint32(at + o, true));
    if (len < 28 + w * h * 4) throw new Error(fill(WORDS.BAD_FRAME, id));
    const pixels = new Uint8Array(v.buffer, v.byteOffset + at + 28, w * h * 4);
    if (whole) {
      const shadow = { w, h, flags, pixels: pixels.slice() };
      this.shadows.set(id, shadow);
      this.upload(id, shadow);
      return;
    }
    const shadow = this.shadows.get(id);
    if (!shadow || x + w > shadow.w || y + h > shadow.h) throw new Error(fill(WORDS.BAD_FRAME, id));
    for (let row = 0; row < h; row++) {
      shadow.pixels.set(pixels.subarray(row * w * 4, (row + 1) * w * 4), ((y + row) * shadow.w + x) * 4);
    }
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.textures.get(id));
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, x, y, w, h, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  }

  /** Uploads a texture whole. */
  upload(id, { w, h, flags, pixels }) {
    const gl = this.gl;
    let texture = this.textures.get(id);
    if (!texture) this.textures.set(id, (texture = gl.createTexture()));
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    // Flag 1 filters linearly, flag 2 repeats past the edges.
    const filter = flags & 1 ? gl.LINEAR : gl.NEAREST;
    const wrap = flags & 2 ? gl.REPEAT : gl.CLAMP_TO_EDGE;
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  }

  /** Sets a texture to a decoded picture, drawn smaller by its half sizes. */
  setPicture(id, bitmap) {
    const gl = this.gl;
    let texture = this.textures.get(id);
    if (!texture) this.textures.set(id, (texture = gl.createTexture()));
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
    gl.generateMipmap(gl.TEXTURE_2D);
  }

  freeTexture(id) {
    this.gl.deleteTexture(this.textures.get(id));
    this.textures.delete(id);
    this.shadows.delete(id);
  }

  /** Takes a frame's geometry; `paint` draws it. Copies: the module's
   * memory may move before the next paint. */
  geometry(kind, v, at, len) {
    const bytes = new Uint8Array(v.buffer, v.byteOffset + at, len);
    const gl = this.gl;
    if (kind === OUT.VERTICES) {
      gl.bindBuffer(gl.ARRAY_BUFFER, this.vertices);
      gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STREAM_DRAW);
    } else if (kind === OUT.INDICES) {
      gl.bindVertexArray(this.vao);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indices);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, bytes, gl.STREAM_DRAW);
      gl.bindVertexArray(null);
    } else if (kind === OUT.DRAWS) {
      this.draws = bytes.slice();
    }
  }

  /** Draws the newest geometry at `ppp` device pixels per point. */
  paint(ppp) {
    const gl = this.gl;
    // Past what the GPU allows, the buffer is smaller than the canvas
    // asked and the canvas stretches it: points go to the buffer's own
    // pixels.
    const width = gl.drawingBufferWidth;
    const height = gl.drawingBufferHeight;
    const [sx, sy] = [(ppp * width) / this.canvas.width, (ppp * height) / this.canvas.height];
    gl.viewport(0, 0, width, height);
    gl.disable(gl.CULL_FACE);
    gl.disable(gl.DEPTH_TEST);
    gl.enable(gl.SCISSOR_TEST);
    gl.enable(gl.BLEND);
    gl.blendEquationSeparate(gl.FUNC_ADD, gl.FUNC_ADD);
    gl.blendFuncSeparate(gl.ONE, gl.ONE_MINUS_SRC_ALPHA, gl.ONE_MINUS_DST_ALPHA, gl.ONE);
    gl.scissor(0, 0, width, height);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.useProgram(this.program);
    gl.uniform2f(this.screen, width / sx, height / sy);
    gl.bindVertexArray(this.vao);
    gl.activeTexture(gl.TEXTURE0);
    const v = new DataView(this.draws.buffer);
    for (let at = 0; at + 32 <= this.draws.length; at += 32) {
      const clear = v.getUint32(at, true);
      const [x0, y0, x1, y1] = [4, 8, 12, 16].map((o) => v.getFloat32(at + o, true));
      const px0 = clamp(Math.round(x0 * sx), 0, width);
      const py0 = clamp(Math.round(y0 * sy), 0, height);
      const px1 = clamp(Math.round(x1 * sx), px0, width);
      const py1 = clamp(Math.round(y1 * sy), py0, height);
      if (px1 === px0 || py1 === py0) continue;
      gl.scissor(px0, height - py1, px1 - px0, py1 - py0);
      if (clear) {
        gl.clearColor(0, 0, 0, 0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        continue;
      }
      const texture = this.textures.get(v.getUint32(at + 20, true));
      if (!texture) continue;
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.drawElements(gl.TRIANGLES, v.getUint32(at + 28, true), gl.UNSIGNED_INT, v.getUint32(at + 24, true) * 4);
    }
    gl.bindVertexArray(null);
  }
}

function clamp(x, lo, hi) {
  return Math.min(Math.max(x, lo), hi);
}

function program(gl, vertex, fragment) {
  const shader = (type, source) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, source);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    return s;
  };
  const p = gl.createProgram();
  gl.attachShader(p, shader(gl.VERTEX_SHADER, vertex));
  gl.attachShader(p, shader(gl.FRAGMENT_SHADER, fragment));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
  return p;
}
