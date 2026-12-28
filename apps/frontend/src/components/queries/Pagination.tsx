import { Button } from "@/components/ui/button";

interface PaginationProps {
  page: number;
  totalPages: number | undefined;
  onChange: (page: number) => void;
}

export const Pagination = ({ page, totalPages, onChange }: PaginationProps) => {
  return (
    <div className="mt-4 flex items-center justify-between gap-1 sm:gap-2">
      <Button
        variant="outline"
        className="max-sm:px-2.5"
        disabled={page <= 1}
        onClick={() => onChange(page - 1)}
      >
        Précédent
      </Button>
      <span className="min-w-24 text-sm max-sm:min-w-0 max-sm:flex-1 max-sm:text-center text-muted-foreground">
        Page {page} / {totalPages === undefined ? "–" : Math.max(1, totalPages)}
      </span>
      <Button
        variant="outline"
        className="max-sm:px-2.5"
        disabled={page >= (totalPages ?? 1)}
        onClick={() => onChange(page + 1)}
      >
        Suivant
      </Button>
    </div>
  );
};
