//! Tipos semánticos con schemas JSON descriptivos.
//!
//! Estos tipos wrapper resuelven el problema de `serde_json::Value` que genera
//! schemas vacíos `{}` sin descripción. Al usar estos tipos en parámetros de
//! tools, los schemas generados incluyen `description` y `type` apropiados.
//!
//! # Ejemplo
//!
//! ```rust,ignore
//! // `ignore`: la macro `#[tool]` genera `crate::serde` cuando se expande dentro
//! // de la propia crate flojo-mcp, así que este ejemplo sólo compila como lo
//! // hace un consumidor real (fuera de esta crate). El comportamiento de la macro
//! // está cubierto por los tests de `tester`.
//! use flojo_mcp::prelude::*;
//! use flojo_mcp::types::{GodotDict, Vector2};
//!
//! #[tool(description = "Add a node")]
//! async fn node_add(
//!     node_type: String,
//!     properties: Option<GodotDict>,
//!     position: Option<Vector2>,
//! ) -> Result<serde_json::Value, ToolError> {
//!     // ...
//!     Ok(serde_json::json!({"ok": true}))
//! }
//! ```

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ============================================================================
// Tipos dinámicos (Variant)
// ============================================================================

/// Godot Variant: cualquier valor (dict, array, string, number, bool, Vector2/3, Color, Transform, etc.)
///
/// Equivalente a `serde_json::Value` pero con schema descriptivo.
/// Úsalo cuando el parámetro acepta múltiples tipos de datos.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(
    description = "Godot Variant: any value (dict, array, string, number, bool, Vector2/3, Color, Transform, etc.)"
)]
pub struct GodotVariant(pub serde_json::Value);

impl From<serde_json::Value> for GodotVariant {
    fn from(v: serde_json::Value) -> Self {
        Self(v)
    }
}

impl From<GodotVariant> for serde_json::Value {
    fn from(v: GodotVariant) -> Self {
        v.0
    }
}

/// Dictionary: pares {key: value} donde key es string y value es cualquier Variant.
///
/// Úsalo para propiedades de nodos, configuraciones, o cualquier estructura clave-valor.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(
    description = "Dictionary: {key: value} pairs where key is string and value is any Variant"
)]
pub struct GodotDict(pub HashMap<String, serde_json::Value>);

impl From<HashMap<String, serde_json::Value>> for GodotDict {
    fn from(v: HashMap<String, serde_json::Value>) -> Self {
        Self(v)
    }
}

impl From<GodotDict> for HashMap<String, serde_json::Value> {
    fn from(v: GodotDict) -> Self {
        v.0
    }
}

impl From<GodotDict> for serde_json::Value {
    fn from(v: GodotDict) -> Self {
        serde_json::to_value(v.0).unwrap_or(serde_json::Value::Object(serde_json::Map::new()))
    }
}

/// Array: lista ordenada de valores Variant.
///
/// Úsalo para listas de nodos, coordenadas múltiples, o colecciones heterogéneas.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "Array: ordered list of Variant values")]
pub struct GodotArray(pub Vec<serde_json::Value>);

impl From<Vec<serde_json::Value>> for GodotArray {
    fn from(v: Vec<serde_json::Value>) -> Self {
        Self(v)
    }
}

impl From<GodotArray> for Vec<serde_json::Value> {
    fn from(v: GodotArray) -> Self {
        v.0
    }
}

impl From<GodotArray> for serde_json::Value {
    fn from(v: GodotArray) -> Self {
        serde_json::to_value(v.0).unwrap_or(serde_json::Value::Array(vec![]))
    }
}

// ============================================================================
// Vectores
// ============================================================================

/// Vector 2D (x, y). Usado para posiciones, tamaños, velocidades en 2D.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "2D vector (x, y) for positions, sizes, velocities")]
pub struct Vector2 {
    /// X coordinate
    pub x: f64,
    /// Y coordinate
    pub y: f64,
}

/// Vector 3D (x, y, z). Usado para posiciones, tamaños, velocidades en 3D.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "3D vector (x, y, z) for positions, sizes, velocities")]
pub struct Vector3 {
    /// X coordinate
    pub x: f64,
    /// Y coordinate
    pub y: f64,
    /// Z coordinate
    pub z: f64,
}

/// Vector 2D entero (x, y). Usado para coordenadas de tile, índices de grid.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "2D integer vector (x, y) for tile coordinates, grid indices")]
pub struct Vector2i {
    /// X coordinate (integer)
    pub x: i64,
    /// Y coordinate (integer)
    pub y: i64,
}

/// Vector 3D entero (x, y, z). Usado para coordenadas de voxel, índices de grid 3D.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "3D integer vector (x, y, z) for voxel coordinates, grid indices")]
pub struct Vector3i {
    /// X coordinate (integer)
    pub x: i64,
    /// Y coordinate (integer)
    pub y: i64,
    /// Z coordinate (integer)
    pub z: i64,
}

// ============================================================================
// Color
// ============================================================================

/// Color RGBA con componentes en rango [0, 1].
///
/// Usado para colores de nodos, materiales, shaders, UI.
/// Todos los componentes (r, g, b, a) deben estar en el rango [0, 1].
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug)]
#[schemars(description = "RGBA color with components in range [0, 1]")]
pub struct Color {
    /// Red component [0, 1]
    pub r: f64,
    /// Green component [0, 1]
    pub g: f64,
    /// Blue component [0, 1]
    pub b: f64,
    /// Alpha (opacity) component [0, 1], default 1.0
    pub a: f64,
}

impl Default for Color {
    fn default() -> Self {
        Self {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }
    }
}

// ============================================================================
// Rectángulos
// ============================================================================

/// Rectángulo 2D (position, size). Usado para bounding boxes, áreas, regiones.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "2D rectangle with position (x, y) and size (width, height)")]
pub struct Rect2 {
    /// Top-left corner X
    pub x: f64,
    /// Top-left corner Y
    pub y: f64,
    /// Width (must be >= 0)
    pub width: f64,
    /// Height (must be >= 0)
    pub height: f64,
}

/// Rectángulo 2D entero. Usado para regiones de textura, tilemaps.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "2D integer rectangle with position (x, y) and size (width, height)")]
pub struct Rect2i {
    /// Top-left corner X (integer)
    pub x: i64,
    /// Top-left corner Y (integer)
    pub y: i64,
    /// Width (integer, must be >= 0)
    pub width: i64,
    /// Height (integer, must be >= 0)
    pub height: i64,
}

// ============================================================================
// Transforms
// ============================================================================

/// Transform 2D: matriz 3x2 para transformación 2D (rotación, escala, traslación).
///
/// Equivalente a `Transform2D` de Godot.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "2D transformation matrix (3x2) with origin, x_axis, y_axis")]
pub struct Transform2D {
    /// Origin (translation)
    pub origin: Vector2,
    /// X axis (rotation + scale)
    pub x_axis: Vector2,
    /// Y axis (rotation + scale)
    pub y_axis: Vector2,
}

/// Transform 3D: matriz 4x3 para transformación 3D (rotación, escala, traslación).
///
/// Equivalente a `Transform3D` de Godot.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "3D transformation matrix (4x3) with origin and basis (x, y, z axes)")]
pub struct Transform3D {
    /// Origin (translation)
    pub origin: Vector3,
    /// Basis (rotation + scale)
    pub basis: Basis,
}

/// Basis 3D: tres vectores que definen rotación y escala.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "3D basis with x, y, z axes (rotation + scale)")]
pub struct Basis {
    /// X axis
    pub x: Vector3,
    /// Y axis
    pub y: Vector3,
    /// Z axis
    pub z: Vector3,
}

// ============================================================================
// Quaternion
// ============================================================================

/// Quaternion para rotaciones 3D (x, y, z, w).
///
/// Alternativa a Euler angles para evitar gimbal lock.
/// El componente w es el escalar, default 1.0 (identidad).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug)]
#[schemars(description = "Quaternion for 3D rotations (x, y, z, w) where w is scalar, default 1.0")]
pub struct Quaternion {
    /// X component
    pub x: f64,
    /// Y component
    pub y: f64,
    /// Z component
    pub z: f64,
    /// W component (scalar), default 1.0 for identity
    pub w: f64,
}

impl Default for Quaternion {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }
    }
}

// ============================================================================
// Plane
// ============================================================================

/// Plano 3D definido por normal y distancia.
///
/// Usado para colisiones, raycast, geometría.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "3D plane defined by normal vector and distance from origin")]
pub struct Plane {
    /// Normal vector (perpendicular to plane)
    pub normal: Vector3,
    /// Distance from origin along normal
    pub d: f64,
}

// ============================================================================
// AABB (Axis-Aligned Bounding Box)
// ============================================================================

/// Bounding box 3D alineada a ejes.
///
/// Usado para colisiones, culling, spatial queries.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default)]
#[schemars(description = "3D axis-aligned bounding box with position and size")]
pub struct AABB {
    /// Minimum corner (position)
    pub position: Vector3,
    /// Size (extent)
    pub size: Vector3,
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use schemars::schema_for;

    #[test]
    fn godot_variant_has_description() {
        let schema = schema_for!(GodotVariant);
        let json = serde_json::to_value(&schema).unwrap();
        assert!(json["description"].as_str().unwrap().contains("Variant"));
    }

    #[test]
    fn godot_dict_has_description() {
        let schema = schema_for!(GodotDict);
        let json = serde_json::to_value(&schema).unwrap();
        assert!(json["description"].as_str().unwrap().contains("Dictionary"));
    }

    #[test]
    fn vector2_has_description() {
        let schema = schema_for!(Vector2);
        let json = serde_json::to_value(&schema).unwrap();
        assert!(json["description"].as_str().unwrap().contains("2D vector"));
    }

    #[test]
    fn color_has_description() {
        let schema = schema_for!(Color);
        let json = serde_json::to_value(&schema).unwrap();
        assert!(json["description"].as_str().unwrap().contains("RGBA"));
    }

    #[test]
    fn transform3d_has_description() {
        let schema = schema_for!(Transform3D);
        let json = serde_json::to_value(&schema).unwrap();
        assert!(
            json["description"]
                .as_str()
                .unwrap()
                .contains("3D transformation")
        );
    }

    #[test]
    fn quaternion_has_description() {
        let schema = schema_for!(Quaternion);
        let json = serde_json::to_value(&schema).unwrap();
        assert!(json["description"].as_str().unwrap().contains("Quaternion"));
    }

    #[test]
    fn godot_variant_converts_from_value() {
        let value = serde_json::json!({"key": "value"});
        let variant: GodotVariant = value.clone().into();
        let back: serde_json::Value = variant.into();
        assert_eq!(value, back);
    }

    #[test]
    fn godot_dict_converts_from_hashmap() {
        let mut map = HashMap::new();
        map.insert("key".to_string(), serde_json::json!("value"));
        let dict: GodotDict = map.clone().into();
        let back: HashMap<String, serde_json::Value> = dict.into();
        assert_eq!(map, back);
    }
}
