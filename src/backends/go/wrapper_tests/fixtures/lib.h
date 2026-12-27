#include <stdint.h>

typedef uint64_t demoHandle;

demoHandle demo_point_from_json(const char *json);
char *demo_point_to_json(demoHandle handle);
void demo_point_free(demoHandle handle);
void demo_free_string(char *value);
