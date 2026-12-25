struct Scene {
    // The camera's rotation, by rows.
    rotation: array<vec4f, 3>,
    // Where the model's center is in front of the camera.
    offset: vec4f,
    // The scale of x and y, and how depth is worked out.
    projection: vec4f,
    // The color of the selected face.
    highlight: vec4f,
    // The number of the selected face, or -1.
    selected: vec4f,
}
@group(0) @binding(0) var<uniform> scene: Scene;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) color: vec3f,
}

@vertex
fn vs_main(@location(0) position: vec3f, @location(1) normal: vec3f, @location(2) face: f32) -> Vertex {
    let rotation = transpose(mat3x3f(scene.rotation[0].xyz, scene.rotation[1].xyz, scene.rotation[2].xyz));
    let place = rotation * position + scene.offset.xyz;
    // Light from above the camera, to the left. It stays there as the model turns.
    let light = max(dot(rotation * normal, normalize(vec3f(-0.4, 0.6, 0.8))), 0.0);
    let base = select(vec3f(0.35, 0.42, 0.5), scene.highlight.rgb, face == scene.selected.x);

    var vertex: Vertex;
    vertex.position = vec4f(
        place.xy * scene.projection.xy,
        place.z * scene.projection.z + scene.projection.w,
        -place.z,
    );
    vertex.color = base * (0.15 + 0.85 * light);
    return vertex;
}

@fragment
fn fs_main(vertex: Vertex) -> @location(0) vec4f {
    return vec4f(vertex.color, 1.0);
}
