# ruff: noqa: S101, INP001, D101, D102 ~keep A test probe asserts.
import sample


class Host:
    def work(self, job: object) -> str:
        assert type(job) is sample.Job, type(job)
        return str(job.attempts)


assert sample.run_worker(Host()) == "3"
