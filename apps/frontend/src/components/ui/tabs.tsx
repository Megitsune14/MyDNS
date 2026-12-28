import * as React from "react";
import * as TabsPrimitive from "@radix-ui/react-tabs";
import { MotionConfig, motion } from "motion/react";
import { cn } from "@/lib/utils";

const SLIDE = { duration: 0.25, ease: [0.77, 0, 0.175, 1] } as const;

const ActiveTab = React.createContext<{ value: string | undefined; pillId: string }>({
  value: undefined,
  pillId: "",
});

const Tabs = ({
  className,
  value,
  defaultValue,
  onValueChange,
  ...props
}: React.ComponentProps<typeof TabsPrimitive.Root>) => {
  const pillId = React.useId();
  const [selected, setSelected] = React.useState(defaultValue);
  const active = value ?? selected;

  return (
    <ActiveTab value={{ value: active, pillId }}>
      <MotionConfig reducedMotion="user" transition={SLIDE}>
        <TabsPrimitive.Root
          className={cn("flex flex-col gap-4", className)}
          value={active}
          onValueChange={(next) => {
            setSelected(next);
            onValueChange?.(next);
          }}
          {...props}
        />
      </MotionConfig>
    </ActiveTab>
  );
};

const TabsList = ({ className, ...props }: React.ComponentProps<typeof TabsPrimitive.List>) => {
  return (
    <TabsPrimitive.List
      className={cn(
        "isolate inline-flex h-12 items-center justify-center gap-1 self-start rounded-md border bg-card p-1 text-muted-foreground max-sm:flex max-sm:w-full",
        className,
      )}
      {...props}
    />
  );
};

const TabsTrigger = ({
  className,
  children,
  value,
  ...props
}: React.ComponentProps<typeof TabsPrimitive.Trigger>) => {
  const active = React.use(ActiveTab);

  return (
    <TabsPrimitive.Trigger
      className={cn(
        "focus-ring hit-area inline-flex h-full cursor-pointer items-center justify-center rounded-sm px-3 text-sm font-semibold whitespace-nowrap transition-colors duration-250 hover:text-foreground active:text-foreground max-sm:flex-1 max-sm:px-1 disabled:pointer-events-none disabled:opacity-45 data-[state=active]:text-bright [--hit-y:5px]",
        className,
      )}
      value={value}
      {...props}
    >
      {active.value === value && (
        <motion.span
          layoutId={active.pillId}
          layoutDependency={active.value}
          className="absolute inset-0 -z-10 bg-muted"
          style={{ borderRadius: 8 }}
        />
      )}
      {children}
    </TabsPrimitive.Trigger>
  );
};

const TabsContent = ({
  className,
  ...props
}: React.ComponentProps<typeof TabsPrimitive.Content>) => {
  return (
    <TabsPrimitive.Content className={cn("flex-1 focus-ring rounded-lg", className)} {...props} />
  );
};

export { Tabs, TabsList, TabsTrigger, TabsContent };
