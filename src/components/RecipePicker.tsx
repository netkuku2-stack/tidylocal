import { useEffect, useState } from "react";
import { BookmarkPlus, Check, Layers3, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { deleteRecipe, listRecipes, saveRecipe } from "@/lib/tauri";
import { useApp } from "@/store/AppStore";
import type { Recipe } from "@/types";

/** Saved rule recipes. Built-ins ship with the app; user recipes live in
 *  the local app data folder and are reusable from the --json CLI as well. */
export function RecipePicker() {
  const { settings, updateSettings } = useApp();
  const [recipes, setRecipes] = useState<Recipe[]>([]);
  const [name, setName] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function refresh() {
    try {
      setRecipes(await listRecipes());
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function apply(recipe: Recipe) {
    updateSettings({ customRules: recipe.rules });
    setMessage(`Applied recipe "${recipe.name}" (${recipe.rules.length} rules).`);
  }

  async function save() {
    const trimmed = name.trim().toLowerCase();
    if (!trimmed) {
      setMessage("Enter a recipe name first.");
      return;
    }
    setBusy(true);
    try {
      const saved = await saveRecipe(
        trimmed,
        `Saved from TidyLocal · ${new Date().toISOString().slice(0, 10)}`,
        settings.customRules,
      );
      setName("");
      setMessage(`Saved recipe "${saved.name}".`);
      await refresh();
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  async function remove(recipe: Recipe) {
    setBusy(true);
    try {
      await deleteRecipe(recipe.name);
      setMessage(`Deleted recipe "${recipe.name}".`);
      await refresh();
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  const activeIds = new Set(settings.customRules.map((rule) => rule.id));

  return (
    <div>
      <div className="mb-3 flex items-center gap-2">
        <Layers3 size={14} className="text-brand-2" />
        <p className="text-[12px] font-medium text-ink">Recipes</p>
        <span className="text-[10.5px] text-ink-3">
          — reusable rule sets, also available to <code>tidylocal --json --recipe</code>
        </span>
      </div>

      <div className="grid gap-2 sm:grid-cols-2">
        {recipes.map((recipe) => {
          const active = recipe.rules.length > 0 && recipe.rules.every((rule) => activeIds.has(rule.id));
          return (
            <div
              key={recipe.name}
              className="flex items-start gap-2 rounded-xl border border-line bg-surface-2/60 p-3"
            >
              <button
                type="button"
                onClick={() => void apply(recipe)}
                className="min-w-0 flex-1 text-left"
                title={recipe.description}
              >
                <span className="flex items-center gap-1.5">
                  <span className="truncate text-[12px] font-medium text-ink">{recipe.name}</span>
                  {active && <Check size={12} className="shrink-0 text-brand-2" />}
                  {recipe.builtIn && <span className="text-[9px] text-ink-3">built-in</span>}
                </span>
                <span className="mt-1 block text-[10.5px] leading-[1.5] text-ink-3">
                  {recipe.description}
                </span>
                <span className="mt-1 block font-mono text-[9.5px] text-ink-3/80">
                  {recipe.rules.length} rules
                </span>
              </button>
              {!recipe.builtIn && (
                <button
                  type="button"
                  onClick={() => void remove(recipe)}
                  disabled={busy}
                  title={`Delete recipe ${recipe.name}`}
                  className="rounded-md p-1.5 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
                >
                  <Trash2 size={13} />
                </button>
              )}
            </div>
          );
        })}
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-2">
        <input
          value={name}
          onChange={(event) => setName(event.target.value)}
          placeholder="new-recipe-name"
          aria-label="New recipe name"
          className="h-8 min-w-0 flex-1 rounded-lg border border-line bg-surface-2 px-2.5 font-mono text-[11px] text-ink outline-none placeholder:text-ink-3 focus:border-brand/50"
        />
        <Button
          size="sm"
          variant="secondary"
          onClick={() => void save()}
          disabled={busy || settings.customRules.length === 0}
          loading={busy}
          icon={!busy ? <BookmarkPlus size={12} /> : undefined}
          title="Save the current custom rules as a named recipe"
        >
          Save current rules
        </Button>
      </div>
      {message && <p className="mt-2 text-[10.5px] text-ink-3">{message}</p>}
    </div>
  );
}
