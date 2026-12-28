import { Combobox as ComboboxPrimitive } from "@base-ui/react/combobox";
import { Check, ChevronDown, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { InputGroup, INPUT_GROUP_INPUT } from "@/components/ui/input-group";

interface ComboboxProps<T> {
  items: readonly T[];
  value: T | null;
  onValueChange: (value: T | null) => void;
  getKey: (item: T) => string;
  getLabel: (item: T) => string;
  label: string;
  placeholder: string;
  emptyLabel: string;
  clearLabel: string;
  className?: string;
}

export const Combobox = <T,>({
  items,
  value,
  onValueChange,
  getKey,
  getLabel,
  label,
  placeholder,
  emptyLabel,
  clearLabel,
  className,
}: ComboboxProps<T>) => (
  <ComboboxPrimitive.Root
    items={items}
    value={value}
    onValueChange={onValueChange}
    itemToStringLabel={getLabel}
    isItemEqualToValue={(a, b) => getKey(a) === getKey(b)}
  >
    <ComboboxPrimitive.InputGroup render={<InputGroup className={className} />}>
      <ComboboxPrimitive.Input
        aria-label={label}
        placeholder={placeholder}
        className={`${INPUT_GROUP_INPUT} not-focus:placeholder:text-foreground!`}
      />
      {value === null ? (
        <ComboboxPrimitive.Trigger
          render={<Button variant="ghost" size="icon" aria-label="Ouvrir la liste" />}
        >
          <ChevronDown className="text-muted-foreground" />
        </ComboboxPrimitive.Trigger>
      ) : (
        <ComboboxPrimitive.Clear
          render={<Button variant="ghost" size="icon" aria-label={clearLabel} />}
        >
          <X />
        </ComboboxPrimitive.Clear>
      )}
    </ComboboxPrimitive.InputGroup>
    <ComboboxPrimitive.Portal>
      <ComboboxPrimitive.Positioner sideOffset={4} align="start" className="z-50">
        <ComboboxPrimitive.Popup className="w-(--anchor-width) origin-(--transform-origin) overflow-hidden rounded-md border border-border bg-popover text-foreground shadow-(--shadow-card) transition-[opacity,scale] duration-150 ease-out data-ending-style:opacity-0 data-starting-style:scale-95 data-starting-style:opacity-0 motion-reduce:transition-none">
          <ComboboxPrimitive.Empty className="px-3 py-2 text-sm text-muted-foreground empty:hidden">
            {emptyLabel}
          </ComboboxPrimitive.Empty>
          <ComboboxPrimitive.List className="max-h-[min(20rem,var(--available-height))] scroll-py-1 overflow-y-auto overscroll-contain p-1 data-empty:p-0">
            {(item: T) => (
              <ComboboxPrimitive.Item
                key={getKey(item)}
                value={item}
                className="relative flex min-h-10 cursor-default items-center rounded-sm py-1.5 pr-8 pl-2 text-base outline-none pointer-coarse:min-h-11 select-none active:bg-muted data-highlighted:bg-muted"
              >
                <span className="truncate">{getLabel(item)}</span>
                <ComboboxPrimitive.ItemIndicator className="absolute right-2">
                  <Check className="size-4" />
                </ComboboxPrimitive.ItemIndicator>
              </ComboboxPrimitive.Item>
            )}
          </ComboboxPrimitive.List>
        </ComboboxPrimitive.Popup>
      </ComboboxPrimitive.Positioner>
    </ComboboxPrimitive.Portal>
  </ComboboxPrimitive.Root>
);
