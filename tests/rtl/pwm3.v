// Mixed design: three 8-bit PWM channels on one free-running counter. Duty registers written over
// a small bus, magnitude compares, registered outputs.
module pwm3(input clk, input wr, input [1:0] a, input [7:0] d, output reg [2:0] pwm, output wrap);
  reg [7:0] cnt;
  reg [7:0] duty0, duty1, duty2;
  always @(posedge clk) begin
    cnt <= cnt + 8'd1;
    if (wr && a == 2'd0) duty0 <= d;
    if (wr && a == 2'd1) duty1 <= d;
    if (wr && a == 2'd2) duty2 <= d;
    pwm <= {cnt < duty2, cnt < duty1, cnt < duty0};
  end
  assign wrap = &cnt;
endmodule
