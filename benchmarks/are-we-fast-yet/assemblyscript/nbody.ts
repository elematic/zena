// The Computer Language Benchmarks Game
// http://shootout.alioth.debian.org/
//
//     contributed by Mark C. Lewis
// modified slightly by Chad Whipkey
//
// Based on nbody.java ported to SOM, and then JavaScript by Stefan Marr.

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.

import {Benchmark, print} from './benchmark';

const PI = 3.141592653589793;
const SOLAR_MASS = 4.0 * PI * PI;
const DAYS_PER_YEAR = 365.24;

class Body {
  x: f64;
  y: f64;
  z: f64;
  vx: f64;
  vy: f64;
  vz: f64;
  mass: f64;

  constructor(x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64, mass: f64) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.vx = vx * DAYS_PER_YEAR;
    this.vy = vy * DAYS_PER_YEAR;
    this.vz = vz * DAYS_PER_YEAR;
    this.mass = mass * SOLAR_MASS;
  }

  offsetMomentum(px: f64, py: f64, pz: f64): void {
    this.vx = -(px / SOLAR_MASS);
    this.vy = -(py / SOLAR_MASS);
    this.vz = -(pz / SOLAR_MASS);
  }

  static jupiter(): Body {
    return new Body(
      4.8414314424647209,
      -1.16032004402742839,
      -1.03622044471123109e-1,
      1.66007664274403694e-3,
      7.69901118419740425e-3,
      -6.90460016972063023e-5,
      9.54791938424326609e-4,
    );
  }

  static saturn(): Body {
    return new Body(
      8.34336671824457987,
      4.12479856412430479,
      -4.03523417114321381e-1,
      -2.76742510726862411e-3,
      4.99852801234917238e-3,
      2.30417297573763929e-5,
      2.85885980666130812e-4,
    );
  }

  static uranus(): Body {
    return new Body(
      1.2894369562139131e1,
      -1.51111514016986312e1,
      -2.23307578892655734e-1,
      2.96460137564761618e-3,
      2.3784717395948095e-3,
      -2.96589568540237556e-5,
      4.36624404335156298e-5,
    );
  }

  static neptune(): Body {
    return new Body(
      1.53796971148509165e1,
      -2.59193146099879641e1,
      1.79258772950371181e-1,
      2.68067772490389322e-3,
      1.62824170038242295e-3,
      -9.5159225451971587e-5,
      5.15138902046611451e-5,
    );
  }

  static sun(): Body {
    return new Body(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0);
  }
}

class NBodySystem {
  bodies!: StaticArray<Body>;

  constructor() {
    this.bodies = this.createBodies();
  }

  createBodies(): StaticArray<Body> {
    const bodies: StaticArray<Body> = [
      Body.sun(),
      Body.jupiter(),
      Body.saturn(),
      Body.uranus(),
      Body.neptune(),
    ];

    let px = 0.0;
    let py = 0.0;
    let pz = 0.0;

    for (let i = 0; i < bodies.length; i += 1) {
      const b = bodies[i];
      px += b.vx * b.mass;
      py += b.vy * b.mass;
      pz += b.vz * b.mass;
    }

    bodies[0].offsetMomentum(px, py, pz);

    return bodies;
  }

  advance(dt: f64): void {
    for (let i = 0; i < this.bodies.length; i += 1) {
      const iBody = this.bodies[i];

      for (let j = i + 1; j < this.bodies.length; j += 1) {
        const jBody = this.bodies[j];
        const dx = iBody.x - jBody.x;
        const dy = iBody.y - jBody.y;
        const dz = iBody.z - jBody.z;

        const dSquared = dx * dx + dy * dy + dz * dz;
        const distance = Math.sqrt(dSquared);
        const mag = dt / (dSquared * distance);

        iBody.vx -= dx * jBody.mass * mag;
        iBody.vy -= dy * jBody.mass * mag;
        iBody.vz -= dz * jBody.mass * mag;

        jBody.vx += dx * iBody.mass * mag;
        jBody.vy += dy * iBody.mass * mag;
        jBody.vz += dz * iBody.mass * mag;
      }
    }

    for (let i = 0; i < this.bodies.length; i += 1) {
      const body = this.bodies[i];
      body.x += dt * body.vx;
      body.y += dt * body.vy;
      body.z += dt * body.vz;
    }
  }

  energy(): f64 {
    let e = 0.0;

    for (let i = 0; i < this.bodies.length; i += 1) {
      const iBody = this.bodies[i];
      e +=
        0.5 *
        iBody.mass *
        (iBody.vx * iBody.vx + iBody.vy * iBody.vy + iBody.vz * iBody.vz);

      for (let j = i + 1; j < this.bodies.length; j += 1) {
        const jBody = this.bodies[j];
        const dx = iBody.x - jBody.x;
        const dy = iBody.y - jBody.y;
        const dz = iBody.z - jBody.z;

        const distance = Math.sqrt(dx * dx + dy * dy + dz * dz);
        e -= (iBody.mass * jBody.mass) / distance;
      }
    }
    return e;
  }
}

class NBody extends Benchmark {
  verifyResult(result: f64, innerIterations: i32): bool {
    if (innerIterations == 1) {
      return result == -0.16907495402506745;
    }
    if (innerIterations == 1000) {
      return result == -0.169087605234606;
    }
    if (innerIterations == 2500) {
      return result == -0.16904494640912998;
    }
    if (innerIterations == 6000) {
      return result == -0.16906451438666262;
    }
    if (innerIterations == 15000) {
      return result == -0.169057006678299;
    }
    if (innerIterations == 40000) {
      return result == -0.16905240492390325;
    }
    if (innerIterations == 100000) {
      return result == -0.16907985939165887;
    }
    if (innerIterations == 250000) {
      return result == -0.1690859889909308;
    }
    if (innerIterations == 600000) {
      return result == -0.16909732952327347;
    }
    if (innerIterations == 1500000) {
      return result == -0.1690571525383204;
    }
    if (innerIterations == 4000000) {
      return result == -0.1690492626284344;
    }
    if (innerIterations == 10000000) {
      return result == -0.1690778416543499;
    }
    if (innerIterations == 16000000) {
      return result == -0.1690175726653723;
    }

    print(`No verification result for ${innerIterations} found\n`);
    print(`Result is: ${result}\n`);
    return false;
  }

  innerBenchmarkLoop(innerIterations: i32): bool {
    const system = new NBodySystem();
    for (let i = 0; i < innerIterations; i += 1) {
      system.advance(0.01);
    }

    return this.verifyResult(system.energy(), innerIterations);
  }
}

export function newInstance(): Benchmark {
  return new NBody();
}
