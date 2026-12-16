//! A small quad cage with separate UV islands for the six sides.
use glam::{Vec2, Vec3};
use grid4d_geom::{PolyMesh, primitives};

pub fn head() -> PolyMesh {
    let mut mesh = primitives::cube(Vec3::splat(2.), [15, 24, 10]);
    let mut uv = mesh.uvs().unwrap().to_vec();
    let mut first = 0;
    for (count, x, y) in [
        (240, 0., 0.),
        (240, 1., 0.),
        (150, 2., 0.),
        (150, 0., 1.),
        (360, 1., 1.),
        (360, 2., 1.),
    ] {
        for p in &mut uv[first..first + 4 * count] {
            *p = (*p * 0.88 + Vec2::splat(0.06) + Vec2::new(x, y)) / Vec2::new(3., 2.);
        }
        first += 4 * count;
    }
    mesh.set_uvs(Some(uv)).unwrap();
    for p in mesh.points_mut() {
        let v = p.normalize();
        let x = v.x.abs();
        let y = v.y;
        let hill = |a: f32, b: f32, w: f32, h: f32| (-((x - a) / w).powi(2) - ((y - b) / h).powi(2)).exp();
        let front = v.z.max(0.);
        let ear = hill(0.77, 0.56, 0.13, 0.17);
        let jaw = hill(0., -0.42, 0.68, 0.23);
        let snout = hill(0., -0.16, 0.31, 0.19);
        let cheek = hill(0.5, -0.05, 0.22, 0.21);
        let socket = hill(0.39, 0.21, 0.24, 0.14);
        let brow = hill(0.37, 0.31 + x * 0.17, 0.35, 0.115);
        let neck = hill(0., -0.76, 1., 0.17);
        let collar = hill(0., -0.93, 1., 0.12);
        *p = Vec3::new(
            v.x * (96. + 36. * ear - 28. * neck + 118. * collar),
            134. * y + 57. * ear - 12. * collar,
            v.z * 86.
                + front
                    * (23. * brow - 26. * socket
                        + 17. * cheek
                        + 38. * snout
                        + 21. * jaw
                        + 12. * hill(0., 0.25, 0.11, 0.4)
                        - 9. * hill(0., -0.30, 0.39, 0.05))
                - 30. * neck,
        );
    }
    assert_eq!(mesh.face_count(), 1500);
    mesh
}
