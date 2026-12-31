// Synthetic revision A; all lengths are millimetres. No physical fit claim.
// Projection and solid share the same geometry; annotations are added by the
// declared normalization adapter, never used to manufacture dimensions.
width_mm = 60;
height_mm = 36;
thickness_mm = 3;
hole_diameter_mm = 4;
hole_pitch_mm = 40;
$fn = 64;
view = "solid";
module plate() {
    difference() {
        cube([width_mm, height_mm, thickness_mm], center=true);
        for (x = [-hole_pitch_mm/2, hole_pitch_mm/2])
            translate([x, 0, 0]) cylinder(h=thickness_mm+2, d=hole_diameter_mm, center=true);
    }
}
if (view == "projection") projection(cut=false) plate();
else plate();
