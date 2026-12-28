import type { ComponentProps } from "react";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

interface OptionSelectProps<T extends string> extends Omit<
  ComponentProps<typeof SelectTrigger>,
  "value" | "children"
> {
  value: T | undefined;
  options: readonly { value: T; label: string }[];
  onValueChange: (value: T) => void;
}

export const OptionSelect = <T extends string>({
  value,
  options,
  onValueChange,
  disabled,
  ...props
}: OptionSelectProps<T>) => {
  const handleChange = (next: string) => {
    const selected = options.find((option) => option.value === next);
    if (selected) onValueChange(selected.value);
  };

  return (
    <Select value={value ?? ""} onValueChange={handleChange} disabled={disabled}>
      <SelectTrigger {...props}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map((option) => (
          <SelectItem key={option.value} value={option.value}>
            {option.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
};
