//! Tauri commands exposing saved rule recipes to the settings UI.

use crate::{
    error::TidyError,
    models::AnalysisRule,
    recipes::{self, Recipe},
};

fn message(error: TidyError) -> String {
    error.message()
}

#[tauri::command]
pub fn list_recipes() -> Result<Vec<Recipe>, String> {
    recipes::list().map_err(message)
}

#[tauri::command]
pub fn save_recipe(
    name: String,
    description: String,
    rules: Vec<AnalysisRule>,
) -> Result<Recipe, String> {
    recipes::save(&name, &description, rules).map_err(message)
}

#[tauri::command]
pub fn delete_recipe(name: String) -> Result<(), String> {
    recipes::delete(&name).map_err(message)
}
