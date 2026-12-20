import { Component, ElementRef, NgZone, OnDestroy, OnInit, ViewChild, inject, input, output } from '@angular/core';
import * as THREE from 'three';
import { isDesktop, onLiveMouse } from './api';
import type { MouseLive, Profile } from './models';

type Part = 'left' | 'right' | 'ball' | 'squeeze' | 'middle';

@Component({
  selector: 'a1152-mouse-view',
  standalone: true,
  template: `
    <div class="mouse-stage">
      <canvas #view aria-label="A1152 mouse. Click a sensor to open its shortcut."
        (pointerdown)="pick($event)" (pointerup)="release($event)" (pointercancel)="cancelPick()"></canvas>
      <div class="mouse-readout">
        <p><span>Device polling</span><strong>{{ deviceHz() ? deviceHz() + ' Hz' : 'Not reported' }}</strong></p>
        @if (desktop) {
          <p><span>Live reports</span><strong>{{ live.measuredHz }} Hz</strong></p>
        }
        <p><span>Input source</span><strong>{{ !desktop ? 'Browser' : live.hid ? 'Raw HID' : 'System events' }}</strong></p>
        <div class="sensor-row">
          <span [class.on]="lit('left')">Left sensor</span>
          <span [class.on]="lit('right')">Right sensor</span>
          <span [class.on]="lit('middle')">Ball click</span>
          <span [class.on]="lit('squeeze')">Squeeze</span>
          <span [class.on]="lit('ball')">Scroll</span>
        </div>
        @if (liveError) {
          <p class="warn" role="alert">Live mouse input unavailable: {{ liveError }}</p>
        } @else {
          <p class="note">{{ live.hid ? 'Left and right come from the capacitive shell.' : desktop ? 'Highlights follow button and wheel events from all mice, not raw touch sensors.' : 'Preview tracks clicks and scrolling inside this page.' }} Both side pads light up together.</p>
        }
      </div>
    </div>
  `,
  styles: [`
    :host { display: block; }
    .mouse-stage { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(180px, 0.7fr); gap: 12px; align-items: stretch; }
    canvas { width: 100%; height: 340px; display: block; background: radial-gradient(circle at 50% 70%, #1a1c22, transparent 70%); cursor: pointer; }
    .mouse-readout { display: grid; align-content: start; gap: 8px; }
    .mouse-readout p { display: flex; justify-content: space-between; gap: 8px; }
    .mouse-readout span { color: var(--accent-dim); }
    .mouse-readout .note { display: block; color: var(--accent-dim); font-size: 12px; }
    .sensor-row { display: flex; flex-wrap: wrap; gap: 6px; }
    .sensor-row span { border: 1px solid var(--accent-low); padding: 3px 7px; font-size: 12px; }
    .sensor-row span.on { color: #07140b; background: var(--accent); border-color: var(--accent); }
    @media (max-width: 750px) { .mouse-stage { grid-template-columns: 1fr; } }
  `],
})
export class MouseViewComponent implements OnInit, OnDestroy {
  readonly profile = input<Profile | null>(null);
  readonly deviceHz = input(0);
  readonly openPart = output<Part>();

  @ViewChild('view', { static: true }) private view?: ElementRef<HTMLCanvasElement>;

  live: MouseLive = { left: false, right: false, middle: false, squeeze: false, scroll: false, hid: false, measuredHz: 0 };

  private readonly zone = inject(NgZone);
  private renderer?: THREE.WebGLRenderer;
  private scene?: THREE.Scene;
  private camera?: THREE.PerspectiveCamera;
  private parts = new Map<Part, THREE.Mesh[]>();
  private extras: THREE.Object3D[] = [];
  readonly desktop = isDesktop();
  liveError = '';
  private frame = 0;
  private unsubscribe?: () => void;
  private picked?: Part;
  private openTimer = 0;
  private readonly accent = new THREE.Color();
  private ball?: THREE.Mesh;
  private readonly resize = new ResizeObserver(() => this.fit());

  ngOnInit(): void {
    const canvas = this.view?.nativeElement;
    if (!canvas) return;
    this.zone.runOutsideAngular(() => {
      this.start(canvas);
      this.unsubscribe = onLiveMouse((live) => {
        const last = this.live;
        if (live.left !== last.left || live.right !== last.right || live.middle !== last.middle
          || live.squeeze !== last.squeeze || live.scroll !== last.scroll
          || live.hid !== last.hid || live.measuredHz !== last.measuredHz) {
          this.zone.run(() => { this.live = live; });
        }
      }, error => this.zone.run(() => { this.liveError = String(error); }));
    });
    this.resize.observe(canvas);
  }

  ngOnDestroy(): void {
    this.unsubscribe?.();
    this.cancelPick();
    cancelAnimationFrame(this.frame);
    this.resize.disconnect();
    this.renderer?.dispose();
    this.parts.forEach((meshes) => meshes.forEach((mesh) => this.disposeMesh(mesh)));
    this.extras.forEach((object) => {
      if (object instanceof THREE.Mesh) this.disposeMesh(object);
    });
  }

  private start(canvas: HTMLCanvasElement): void {
    const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(28, 1, 0.1, 40);
    camera.position.set(1.55, 3.35, 3.15);
    camera.lookAt(0, 0.18, 0.2);

    scene.add(new THREE.HemisphereLight(0xf4f7ff, 0x2a241c, 0.85));
    const key = new THREE.DirectionalLight(0xfff6e8, 1.55);
    key.position.set(2.4, 4.2, 2.6);
    scene.add(key);
    const rim = new THREE.DirectionalLight(0xb9c7ff, 0.55);
    rim.position.set(-3.2, 1.6, -2.4);
    scene.add(rim);

    const mouse = new THREE.Group();
    mouse.rotation.y = -0.38;
    scene.add(mouse);

    const shell = new THREE.Mesh(this.shellGeometry(), new THREE.MeshPhysicalMaterial({
      color: 0xf7f4ee,
      roughness: 0.28,
      metalness: 0.02,
      clearcoat: 0.72,
      clearcoatRoughness: 0.22,
    }));
    mouse.add(shell);
    this.extras.push(shell);

    this.addPart(mouse, 'left', this.sensorGeometry(-1), 0xf4f0e8, true);
    this.addPart(mouse, 'right', this.sensorGeometry(1), 0xf4f0e8, true);

    const ballZ = 1.02;
    const surface = this.shellHeight(shell, 0, ballZ);
    const ball = new THREE.Mesh(
      new THREE.SphereGeometry(0.13, 32, 22),
      new THREE.MeshStandardMaterial({ color: 0x8b9096, roughness: 0.34, metalness: 0.14 }),
    );
    ball.position.set(0, surface - 0.035, ballZ);
    ball.userData['part'] = 'ball';
    mouse.add(ball);
    this.parts.set('ball', [ball]);
    this.ball = ball;

    const ring = new THREE.Mesh(
      new THREE.TorusGeometry(0.142, 0.014, 10, 28),
      new THREE.MeshStandardMaterial({ color: 0x6a6e73, roughness: 0.42, metalness: 0.16 }),
    );
    ring.position.set(0, surface + 0.004, ballZ);
    ring.rotation.x = Math.PI / 2;
    ring.userData['part'] = 'middle';
    mouse.add(ring);
    this.parts.set('middle', [ring]);

    this.addPart(mouse, 'squeeze', this.squeezeGeometry(-1), 0x9aa0a6, false);
    this.addPart(mouse, 'squeeze', this.squeezeGeometry(1), 0x9aa0a6, false);

    const logo = new THREE.Mesh(this.logoGeometry(), new THREE.MeshStandardMaterial({
      color: 0xd5d0c6,
      roughness: 0.42,
      metalness: 0.08,
    }));
    logo.position.set(0, this.shellHeight(shell, 0, -0.32) + 0.006, -0.32);
    logo.rotation.x = -Math.PI / 2 + 0.28;
    mouse.add(logo);
    this.extras.push(logo);

    const cable = new THREE.Mesh(
      new THREE.TubeGeometry(new THREE.CatmullRomCurve3([
        new THREE.Vector3(0, 0.08, 1.48),
        new THREE.Vector3(0, 0.05, 1.82),
        new THREE.Vector3(0.08, 0.03, 2.12),
        new THREE.Vector3(0.28, 0.02, 2.38),
      ]), 24, 0.028, 8, false),
      new THREE.MeshStandardMaterial({ color: 0xeeeae2, roughness: 0.48 }),
    );
    mouse.add(cable);
    this.extras.push(cable);

    const shadow = new THREE.Mesh(
      new THREE.CircleGeometry(1.35, 32),
      new THREE.MeshBasicMaterial({ color: 0x000000, transparent: true, opacity: 0.28 }),
    );
    shadow.rotation.x = -Math.PI / 2;
    shadow.position.y = -0.02;
    shadow.scale.set(1.05, 1.55, 1);
    scene.add(shadow);
    this.extras.push(shadow);

    this.accent.setStyle(getComputedStyle(document.documentElement).getPropertyValue('--accent').trim() || '#ffb000');
    this.renderer = renderer;
    this.scene = scene;
    this.camera = camera;
    this.fit();
    const tick = () => {
      this.paint();
      renderer.render(scene, camera);
      this.frame = requestAnimationFrame(tick);
    };
    tick();
  }

  private shellGeometry(): THREE.BufferGeometry {
    const geometry = new THREE.SphereGeometry(1, 96, 64);
    const position = geometry.attributes['position'];
    for (let i = 0; i < position.count; i += 1) {
      let x = position.getX(i);
      let y = position.getY(i);
      let z = position.getZ(i);
      x *= 0.84;
      z *= 1.52;
      if (y < 0) {
        y *= 0.2;
      } else {
        const along = (z + 1.52) / 3.04;
        y *= 0.9 - along * 0.28;
        x *= 1.04 - along * 0.16;
      }
      position.setXYZ(i, x, y, z);
    }
    geometry.computeVertexNormals();
    return geometry;
  }

  private sensorGeometry(side: number): THREE.BufferGeometry {
    // This view faces the mouse from the front-right, so the left sensor is the +X half.
    const geometry = new THREE.SphereGeometry(1.012, 40, 24, side < 0 ? Math.PI / 2 : -Math.PI / 2, Math.PI, 0.12, 0.78);
    const position = geometry.attributes['position'];
    for (let i = 0; i < position.count; i += 1) {
      let x = position.getX(i) * 0.845;
      let y = position.getY(i);
      let z = position.getZ(i) * 1.53;
      const along = (z + 1.53) / 3.06;
      y = Math.max(0, y) * (0.905 - along * 0.28) + 0.008;
      x *= 1.04 - along * 0.16;
      position.setXYZ(i, x, y, z);
    }
    geometry.computeVertexNormals();
    return geometry;
  }

  private squeezeGeometry(side: number): THREE.BufferGeometry {
    const geometry = new THREE.SphereGeometry(0.18, 22, 16);
    geometry.scale(0.34, 0.82, 1.85);
    geometry.translate(side * 0.82, 0.16, -0.02);
    return geometry;
  }

  private shellHeight(shell: THREE.Mesh, x: number, z: number): number {
    shell.updateMatrixWorld(true);
    const origin = shell.localToWorld(new THREE.Vector3(x, 3, z));
    const direction = new THREE.Vector3(0, -1, 0).transformDirection(shell.matrixWorld);
    const ray = new THREE.Raycaster(origin, direction);
    const hit = ray.intersectObject(shell, false)[0];
    if (!hit) return 0.4;
    return shell.worldToLocal(hit.point.clone()).y;
  }

  private logoGeometry(): THREE.BufferGeometry {
    const shape = new THREE.Shape();
    shape.absarc(0, 0, 0.11, 0.35, Math.PI * 1.72, false);
    shape.absarc(0.045, 0.055, 0.045, Math.PI * 0.15, Math.PI * 1.15, true);
    const geometry = new THREE.ExtrudeGeometry(shape, { depth: 0.012, bevelEnabled: false });
    geometry.center();
    return geometry;
  }

  private addPart(parent: THREE.Object3D, part: Part, geometry: THREE.BufferGeometry, color: number, overlay: boolean): void {
    const material = overlay
      ? new THREE.MeshPhysicalMaterial({
        color,
        roughness: 0.3,
        metalness: 0.02,
        transparent: true,
        opacity: 0,
        clearcoat: 0.4,
        depthWrite: false,
        polygonOffset: true,
        polygonOffsetFactor: -1,
      })
      : new THREE.MeshStandardMaterial({ color, roughness: 0.52, metalness: 0.08 });
    const mesh = new THREE.Mesh(geometry, material);
    mesh.userData['part'] = part;
    parent.add(mesh);
    const list = this.parts.get(part) ?? [];
    list.push(mesh);
    this.parts.set(part, list);
  }

  protected lit(part: Part): boolean {
    // Selecting a part with the left button should light the part, not the left sensor.
    if (this.picked) return this.picked === part;
    return part === 'ball' ? this.live.scroll : this.live[part];
  }

  private paint(): void {
    this.parts.forEach((meshes, part) => {
      const on = this.lit(part) || (part === 'ball' && this.lit('middle'));
      for (const mesh of meshes) {
        const material = mesh.material as THREE.MeshStandardMaterial;
        const intensity = on ? 0.8 : 0;
        if (material.emissiveIntensity === intensity) continue;
        material.emissive.copy(this.accent);
        material.emissiveIntensity = intensity;
        if (material.transparent) {
          material.color.copy(this.accent).multiplyScalar(0.35);
          material.opacity = on ? 0.88 : 0;
        }
      }
    });
    if (this.ball && this.live.scroll) this.ball.rotation.x += 0.08;
  }

  pick(event: PointerEvent): void {
    if (event.button !== 0 || !event.isPrimary) return;
    this.cancelPick();
    const canvas = this.view?.nativeElement;
    const camera = this.camera;
    const scene = this.scene;
    if (!canvas || !camera || !scene) return;
    const rect = canvas.getBoundingClientRect();
    const pointer = new THREE.Vector2(
      ((event.clientX - rect.left) / rect.width) * 2 - 1,
      -((event.clientY - rect.top) / rect.height) * 2 + 1,
    );
    const ray = new THREE.Raycaster();
    ray.setFromCamera(pointer, camera);
    const hit = ray.intersectObjects(scene.children, true).find((item) => item.object.userData['part']);
    const part = hit?.object.userData['part'] as Part | undefined;
    if (!part) return;
    this.picked = part;
    canvas.setPointerCapture(event.pointerId);
  }

  release(event: PointerEvent): void {
    const part = this.picked;
    if (!part || !event.isPrimary || event.button !== 0) return;
    // Give a quick click a visible frame before navigation destroys the model.
    this.openTimer = window.setTimeout(() => {
      this.picked = undefined;
      this.openPart.emit(part);
    }, 180);
  }

  cancelPick(): void {
    window.clearTimeout(this.openTimer);
    this.picked = undefined;
  }

  private fit(): void {
    const canvas = this.view?.nativeElement;
    const renderer = this.renderer;
    const camera = this.camera;
    if (!canvas || !renderer || !camera) return;
    const width = Math.max(1, canvas.clientWidth);
    const height = Math.max(1, canvas.clientHeight);
    renderer.setSize(width, height, false);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
  }

  private disposeMesh(mesh: THREE.Mesh): void {
    mesh.geometry.dispose();
    const material = mesh.material;
    if (Array.isArray(material)) material.forEach((item) => item.dispose());
    else material.dispose();
  }
}
