// Mixed design: UART transmitter. A 10-bit baud divider (reload compare), a 10-bit shift
// register, a bit counter and a busy flag: counters, a compare, a shifter and control together.
module uart_tx(input clk, input rst, input start, input [7:0] d, input [9:0] div, output txd, output busy);
  reg [9:0] baud;
  reg [9:0] sh;
  reg [3:0] n;
  reg run;
  wire tick = baud == div;
  always @(posedge clk)
    if (rst) begin baud <= 0; sh <= 10'h3ff; n <= 0; run <= 0; end
    else begin
      baud <= (tick || !run) ? 10'd0 : baud + 10'd1;
      if (!run) begin
        if (start) begin sh <= {1'b1, d, 1'b0}; n <= 0; run <= 1; end
      end else if (tick) begin
        sh <= {1'b1, sh[9:1]};
        n <= n + 4'd1;
        if (n == 4'd9) run <= 0;
      end
    end
  assign txd = sh[0];
  assign busy = run;
endmodule
