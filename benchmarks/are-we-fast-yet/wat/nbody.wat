;; The Computer Language Benchmarks Game
;; http://shootout.alioth.debian.org/
;;
;;     contributed by Mark C. Lewis
;; modified slightly by Chad Whipkey
;;
;; Based on nbody.java ported to SOM, and then JavaScript by Stefan Marr.
;;
;; Hand-written WebAssembly text, following the JavaScript version of the
;; Are We Fast Yet benchmarks: nbody.js.

;; PI is 3.141592653589793. SOLAR_MASS is 4 * PI * PI, written as the
;; number that product is, because a global's initializer cannot multiply
;; floats.
(global $nbody.SOLAR_MASS f64 (f64.const 39.47841760435743))
(global $nbody.DAYS_PER_YEAR f64 (f64.const 365.24))

;; class Body
(type $Body
  (struct
    (field $x (mut f64))
    (field $y (mut f64))
    (field $z (mut f64))
    (field $vx (mut f64))
    (field $vy (mut f64))
    (field $vz (mut f64))
    (field $mass f64)))

(type $nbody.Bodies (array (mut (ref $Body))))

;; class NBodySystem
(type $NBodySystem (struct (field $bodies (ref $nbody.Bodies))))

(elem declare func $NBody.innerBenchmarkLoop)

(data (i32.const 0x480) "No verification result for \00")
(data (i32.const 0x4a0) " found\n\00")
(data (i32.const 0x4b0) "Result is: \00")
(data (i32.const 0x4c0) "\n\00")

;; new Body(x, y, z, vx, vy, vz, mass)
(func $Body.new
  (param $x f64) (param $y f64) (param $z f64)
  (param $vx f64) (param $vy f64) (param $vz f64)
  (param $mass f64)
  (result (ref $Body))
  (struct.new $Body
    (local.get $x)
    (local.get $y)
    (local.get $z)
    (f64.mul (local.get $vx) (global.get $nbody.DAYS_PER_YEAR))
    (f64.mul (local.get $vy) (global.get $nbody.DAYS_PER_YEAR))
    (f64.mul (local.get $vz) (global.get $nbody.DAYS_PER_YEAR))
    (f64.mul (local.get $mass) (global.get $nbody.SOLAR_MASS))))

;; Body.offsetMomentum
(func $Body.offsetMomentum
  (param $this (ref $Body)) (param $px f64) (param $py f64) (param $pz f64)
  (struct.set $Body $vx (local.get $this)
    (f64.neg (f64.div (local.get $px) (global.get $nbody.SOLAR_MASS))))
  (struct.set $Body $vy (local.get $this)
    (f64.neg (f64.div (local.get $py) (global.get $nbody.SOLAR_MASS))))
  (struct.set $Body $vz (local.get $this)
    (f64.neg (f64.div (local.get $pz) (global.get $nbody.SOLAR_MASS)))))

;; Body.jupiter
(func $Body.jupiter (result (ref $Body))
  (call $Body.new
    (f64.const 4.8414314424647209)
    (f64.const -1.16032004402742839)
    (f64.const -1.03622044471123109e-1)
    (f64.const 1.66007664274403694e-3)
    (f64.const 7.69901118419740425e-3)
    (f64.const -6.90460016972063023e-5)
    (f64.const 9.54791938424326609e-4)))

;; Body.saturn
(func $Body.saturn (result (ref $Body))
  (call $Body.new
    (f64.const 8.34336671824457987)
    (f64.const 4.12479856412430479)
    (f64.const -4.03523417114321381e-1)
    (f64.const -2.76742510726862411e-3)
    (f64.const 4.99852801234917238e-3)
    (f64.const 2.30417297573763929e-5)
    (f64.const 2.85885980666130812e-4)))

;; Body.uranus
(func $Body.uranus (result (ref $Body))
  (call $Body.new
    (f64.const 1.2894369562139131e1)
    (f64.const -1.51111514016986312e1)
    (f64.const -2.23307578892655734e-1)
    (f64.const 2.96460137564761618e-3)
    (f64.const 2.3784717395948095e-3)
    (f64.const -2.96589568540237556e-5)
    (f64.const 4.36624404335156298e-5)))

;; Body.neptune
(func $Body.neptune (result (ref $Body))
  (call $Body.new
    (f64.const 1.53796971148509165e1)
    (f64.const -2.59193146099879641e1)
    (f64.const 1.79258772950371181e-1)
    (f64.const 2.68067772490389322e-3)
    (f64.const 1.62824170038242295e-3)
    (f64.const -9.5159225451971587e-5)
    (f64.const 5.15138902046611451e-5)))

;; Body.sun
(func $Body.sun (result (ref $Body))
  (call $Body.new
    (f64.const 0.0) (f64.const 0.0) (f64.const 0.0)
    (f64.const 0.0) (f64.const 0.0) (f64.const 0.0)
    (f64.const 1.0)))

;; new NBodySystem()
(func $NBodySystem.new (result (ref $NBodySystem))
  (struct.new $NBodySystem (call $NBodySystem.createBodies)))

;; NBodySystem.createBodies
(func $NBodySystem.createBodies (result (ref $nbody.Bodies))
  (local $bodies (ref $nbody.Bodies))
  (local $b (ref $Body))
  (local $length i32)
  (local $i i32)
  (local $px f64)
  (local $py f64)
  (local $pz f64)
  (local.set $bodies
    (array.new_fixed $nbody.Bodies 5
      (call $Body.sun)
      (call $Body.jupiter)
      (call $Body.saturn)
      (call $Body.uranus)
      (call $Body.neptune)))

  ;; bodies.forEach
  (local.set $length (array.len (local.get $bodies)))
  (if (i32.lt_s (local.get $i) (local.get $length))
    (then
      (loop $forEach
        (local.set $b
          (array.get $nbody.Bodies (local.get $bodies) (local.get $i)))
        (local.set $px
          (f64.add
            (local.get $px)
            (f64.mul
              (struct.get $Body $vx (local.get $b))
              (struct.get $Body $mass (local.get $b)))))
        (local.set $py
          (f64.add
            (local.get $py)
            (f64.mul
              (struct.get $Body $vy (local.get $b))
              (struct.get $Body $mass (local.get $b)))))
        (local.set $pz
          (f64.add
            (local.get $pz)
            (f64.mul
              (struct.get $Body $vz (local.get $b))
              (struct.get $Body $mass (local.get $b)))))
        (br_if $forEach
          (i32.lt_s
            (local.tee $i (i32.add (local.get $i) (i32.const 1)))
            (local.get $length))))))

  (call $Body.offsetMomentum
    (array.get $nbody.Bodies (local.get $bodies) (i32.const 0))
    (local.get $px)
    (local.get $py)
    (local.get $pz))

  (local.get $bodies))

;; NBodySystem.advance
(func $NBodySystem.advance (param $this (ref $NBodySystem)) (param $dt f64)
  (local $bodies (ref $nbody.Bodies))
  (local $length i32)
  (local $i i32)
  (local $j i32)
  (local $iBody (ref $Body))
  (local $jBody (ref $Body))
  (local $body (ref $Body))
  (local $iMass f64)
  (local $jMass f64)
  (local $dx f64)
  (local $dy f64)
  (local $dz f64)
  (local $dSquared f64)
  (local $distance f64)
  (local $mag f64)
  (local.set $bodies (struct.get $NBodySystem $bodies (local.get $this)))
  (local.set $length (array.len (local.get $bodies)))

  (if (i32.lt_s (local.get $i) (local.get $length))
    (then
      (loop $forI
        (local.set $iBody
          (array.get $nbody.Bodies (local.get $bodies) (local.get $i)))

        (local.set $j (i32.add (local.get $i) (i32.const 1)))
        (if (i32.lt_s (local.get $j) (local.get $length))
          (then
            (loop $forJ
              (local.set $jBody
                (array.get $nbody.Bodies (local.get $bodies) (local.get $j)))
              (local.set $dx
                (f64.sub
                  (struct.get $Body $x (local.get $iBody))
                  (struct.get $Body $x (local.get $jBody))))
              (local.set $dy
                (f64.sub
                  (struct.get $Body $y (local.get $iBody))
                  (struct.get $Body $y (local.get $jBody))))
              (local.set $dz
                (f64.sub
                  (struct.get $Body $z (local.get $iBody))
                  (struct.get $Body $z (local.get $jBody))))

              (local.set $dSquared
                (f64.add
                  (f64.add
                    (f64.mul (local.get $dx) (local.get $dx))
                    (f64.mul (local.get $dy) (local.get $dy)))
                  (f64.mul (local.get $dz) (local.get $dz))))
              (local.set $distance (f64.sqrt (local.get $dSquared)))
              (local.set $mag
                (f64.div
                  (local.get $dt)
                  (f64.mul (local.get $dSquared) (local.get $distance))))

              (local.set $iMass (struct.get $Body $mass (local.get $iBody)))
              (local.set $jMass (struct.get $Body $mass (local.get $jBody)))

              (struct.set $Body $vx (local.get $iBody)
                (f64.sub
                  (struct.get $Body $vx (local.get $iBody))
                  (f64.mul
                    (f64.mul (local.get $dx) (local.get $jMass))
                    (local.get $mag))))
              (struct.set $Body $vy (local.get $iBody)
                (f64.sub
                  (struct.get $Body $vy (local.get $iBody))
                  (f64.mul
                    (f64.mul (local.get $dy) (local.get $jMass))
                    (local.get $mag))))
              (struct.set $Body $vz (local.get $iBody)
                (f64.sub
                  (struct.get $Body $vz (local.get $iBody))
                  (f64.mul
                    (f64.mul (local.get $dz) (local.get $jMass))
                    (local.get $mag))))

              (struct.set $Body $vx (local.get $jBody)
                (f64.add
                  (struct.get $Body $vx (local.get $jBody))
                  (f64.mul
                    (f64.mul (local.get $dx) (local.get $iMass))
                    (local.get $mag))))
              (struct.set $Body $vy (local.get $jBody)
                (f64.add
                  (struct.get $Body $vy (local.get $jBody))
                  (f64.mul
                    (f64.mul (local.get $dy) (local.get $iMass))
                    (local.get $mag))))
              (struct.set $Body $vz (local.get $jBody)
                (f64.add
                  (struct.get $Body $vz (local.get $jBody))
                  (f64.mul
                    (f64.mul (local.get $dz) (local.get $iMass))
                    (local.get $mag))))
              (br_if $forJ
                (i32.lt_s
                  (local.tee $j (i32.add (local.get $j) (i32.const 1)))
                  (local.get $length))))))
        (br_if $forI
          (i32.lt_s
            (local.tee $i (i32.add (local.get $i) (i32.const 1)))
            (local.get $length))))))

  ;; this.bodies.forEach
  (local.set $i (i32.const 0))
  (if (i32.lt_s (local.get $i) (local.get $length))
    (then
      (loop $forEach
        (local.set $body
          (array.get $nbody.Bodies (local.get $bodies) (local.get $i)))
        (struct.set $Body $x (local.get $body)
          (f64.add
            (struct.get $Body $x (local.get $body))
            (f64.mul (local.get $dt) (struct.get $Body $vx (local.get $body)))))
        (struct.set $Body $y (local.get $body)
          (f64.add
            (struct.get $Body $y (local.get $body))
            (f64.mul (local.get $dt) (struct.get $Body $vy (local.get $body)))))
        (struct.set $Body $z (local.get $body)
          (f64.add
            (struct.get $Body $z (local.get $body))
            (f64.mul (local.get $dt) (struct.get $Body $vz (local.get $body)))))
        (br_if $forEach
          (i32.lt_s
            (local.tee $i (i32.add (local.get $i) (i32.const 1)))
            (local.get $length)))))))

;; NBodySystem.energy
(func $NBodySystem.energy (param $this (ref $NBodySystem)) (result f64)
  (local $bodies (ref $nbody.Bodies))
  (local $length i32)
  (local $i i32)
  (local $j i32)
  (local $iBody (ref $Body))
  (local $jBody (ref $Body))
  (local $e f64)
  (local $dx f64)
  (local $dy f64)
  (local $dz f64)
  (local $distance f64)
  (local.set $bodies (struct.get $NBodySystem $bodies (local.get $this)))
  (local.set $length (array.len (local.get $bodies)))

  (if (i32.lt_s (local.get $i) (local.get $length))
    (then
      (loop $forI
        (local.set $iBody
          (array.get $nbody.Bodies (local.get $bodies) (local.get $i)))
        (local.set $e
          (f64.add
            (local.get $e)
            (f64.mul
              (f64.mul
                (f64.const 0.5)
                (struct.get $Body $mass (local.get $iBody)))
              (f64.add
                (f64.add
                  (f64.mul
                    (struct.get $Body $vx (local.get $iBody))
                    (struct.get $Body $vx (local.get $iBody)))
                  (f64.mul
                    (struct.get $Body $vy (local.get $iBody))
                    (struct.get $Body $vy (local.get $iBody))))
                (f64.mul
                  (struct.get $Body $vz (local.get $iBody))
                  (struct.get $Body $vz (local.get $iBody)))))))

        (local.set $j (i32.add (local.get $i) (i32.const 1)))
        (if (i32.lt_s (local.get $j) (local.get $length))
          (then
            (loop $forJ
              (local.set $jBody
                (array.get $nbody.Bodies (local.get $bodies) (local.get $j)))
              (local.set $dx
                (f64.sub
                  (struct.get $Body $x (local.get $iBody))
                  (struct.get $Body $x (local.get $jBody))))
              (local.set $dy
                (f64.sub
                  (struct.get $Body $y (local.get $iBody))
                  (struct.get $Body $y (local.get $jBody))))
              (local.set $dz
                (f64.sub
                  (struct.get $Body $z (local.get $iBody))
                  (struct.get $Body $z (local.get $jBody))))

              (local.set $distance
                (f64.sqrt
                  (f64.add
                    (f64.add
                      (f64.mul (local.get $dx) (local.get $dx))
                      (f64.mul (local.get $dy) (local.get $dy)))
                    (f64.mul (local.get $dz) (local.get $dz)))))
              (local.set $e
                (f64.sub
                  (local.get $e)
                  (f64.div
                    (f64.mul
                      (struct.get $Body $mass (local.get $iBody))
                      (struct.get $Body $mass (local.get $jBody)))
                    (local.get $distance))))
              (br_if $forJ
                (i32.lt_s
                  (local.tee $j (i32.add (local.get $j) (i32.const 1)))
                  (local.get $length))))))
        (br_if $forI
          (i32.lt_s
            (local.tee $i (i32.add (local.get $i) (i32.const 1)))
            (local.get $length))))))
  (local.get $e))

;; NBody.verifyResult
(func $NBody.verifyResult
  (param $result f64) (param $innerIterations i32) (result i32)
  (if (i32.eq (local.get $innerIterations) (i32.const 1))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.16907495402506745)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 1000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.169087605234606)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 2500))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.16904494640912998)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 6000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.16906451438666262)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 15000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.169057006678299)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 40000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.16905240492390325)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 100000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.16907985939165887)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 250000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.1690859889909308)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 600000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.16909732952327347)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 1500000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.1690571525383204)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 4000000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.1690492626284344)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 10000000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.1690778416543499)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 16000000))
    (then
      (return
        (f64.eq (local.get $result) (f64.const -0.1690175726653723)))))

  (call $harness.print (i32.const 0x480))
  (call $harness.printInteger (i64.extend_i32_s (local.get $innerIterations)))
  (call $harness.print (i32.const 0x4a0))
  (call $harness.print (i32.const 0x4b0))
  (call $harness.printFloat (local.get $result))
  (call $harness.print (i32.const 0x4c0))
  (i32.const 0))

;; NBody.innerBenchmarkLoop
(func $NBody.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $system (ref $NBodySystem))
  (local $i i32)
  (local.set $system (call $NBodySystem.new))
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (call $NBodySystem.advance (local.get $system) (f64.const 0.01))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))

  (call $NBody.verifyResult
    (call $NBodySystem.energy (local.get $system))
    (local.get $innerIterations)))

;; exports.newInstance
(func $NBody.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Benchmark (ref.func $NBody.innerBenchmarkLoop)))
